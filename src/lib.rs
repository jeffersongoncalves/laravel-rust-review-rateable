//! Reviews with ratings on several criteria for any model of a Laravel for Rust app: a review
//! per user with a text, a department, a recommendation and an approval flag, one rating per
//! criterion, and averages per criterion, department or overall.
//!
//! A take on codebyray/laravel-review-rateable. The reviewed model is a [`Subject`]: its table
//! (the morph type stored in `reviewable_type`) and its id.

use std::collections::BTreeMap;
use std::fmt::Display;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db::Condition;
use laravel::foundation::ServiceProvider;
use laravel::model::{Model, create, model};
use laravel::time::Timestamp;

/// The reviewed model: its table (`products`) and its id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Subject {
    pub table: String,
    pub id: String,
}

impl Subject {
    /// `Subject::new("products", 7)`: any id that displays (integer, UUID, ULID).
    pub fn new(table: impl Into<String>, id: impl Display) -> Self {
        Self {
            table: table.into(),
            id: id.to_string(),
        }
    }

    /// The subject of a model's key, its table taken from the model.
    pub fn of<M: Model>(id: impl Display) -> Self {
        Self::new(M::META.table, id)
    }
}

/// One review of a model.
#[model(table = "reviews")]
pub struct Review {
    pub id: i64,
    pub reviewable_type: String,
    pub reviewable_id: String,
    pub user_id: Option<String>,
    pub review: Option<String>,
    pub department: String,
    pub recommend: bool,
    pub approved: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The value a review gives one criterion.
#[model(table = "ratings")]
pub struct Rating {
    pub id: i64,
    pub review_id: i64,
    pub key: String,
    pub value: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A review with its ratings.
#[derive(Debug, Clone)]
pub struct Reviewed {
    pub review: Review,
    pub ratings: Vec<Rating>,
}

impl Reviewed {
    /// The value given to `key`, `None` when the review didn't rate it.
    #[must_use]
    pub fn rating(&self, key: &str) -> Option<i64> {
        self.ratings.iter().find(|r| r.key == key).map(|r| r.value)
    }

    /// The mean of the review's ratings, `None` without ratings.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn average(&self) -> Option<f64> {
        mean(self.ratings.iter().map(|r| r.value))
    }
}

#[allow(clippy::cast_precision_loss)]
fn mean(values: impl Iterator<Item = i64>) -> Option<f64> {
    let (sum, n) = values.fold((0, 0), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum as f64 / f64::from(n))
}

/// A rated key of a department and its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Criterion {
    pub key: String,
    pub label: String,
}

impl Criterion {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
        }
    }
}

/// The review-rateable configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRateableConfig {
    /// `REVIEW_RATEABLE_MIN_RATING`, default 1.
    pub min_rating: i64,
    /// `REVIEW_RATEABLE_MAX_RATING`, default 5.
    pub max_rating: i64,
    /// `REVIEW_RATEABLE_APPROVED_REVIEW`: approve new reviews that don't say.
    pub approve_by_default: bool,
    /// The criteria each department rates. A review's ratings must use them.
    pub departments: BTreeMap<String, Vec<Criterion>>,
}

impl Default for ReviewRateableConfig {
    /// Ratings 1..=5 and a `default` department rating overall, customer service, quality and
    /// price.
    fn default() -> Self {
        Self {
            min_rating: 1,
            max_rating: 5,
            approve_by_default: false,
            departments: BTreeMap::from([(
                "default".to_owned(),
                vec![
                    Criterion::new("overall", "Overall Rating"),
                    Criterion::new("customer_service", "Customer Service Rating"),
                    Criterion::new("quality", "Quality Rating"),
                    Criterion::new("price", "Price Rating"),
                ],
            )]),
        }
    }
}

fn config() -> ReviewRateableConfig {
    laravel::config::config()
        .section::<ReviewRateableConfig>()
        .clone()
}

/// A review to add, or the fields to change.
#[derive(Debug, Clone, Default)]
pub struct Input {
    pub user_id: Option<String>,
    pub review: Option<String>,
    /// Default `default`.
    pub department: Option<String>,
    pub recommend: bool,
    /// `None` = `approve_by_default` on add, unchanged on update.
    pub approved: Option<bool>,
    /// Criterion key → value.
    pub ratings: BTreeMap<String, i64>,
}

fn check(input: &Input) -> laravel::Result<String> {
    let config = config();
    let department = input.department.clone().unwrap_or_else(|| "default".into());
    let invalid = |message: String| laravel::abort_with(422, message);
    let Some(criteria) = config.departments.get(&department) else {
        return Err(invalid(format!("Unknown department {department}")));
    };
    for (key, value) in &input.ratings {
        if !criteria.iter().any(|c| &c.key == key) {
            return Err(invalid(format!(
                "{key} is not rated in department {department}"
            )));
        }
        if !(config.min_rating..=config.max_rating).contains(value) {
            return Err(invalid(format!(
                "{key} = {value} is outside {}..{}",
                config.min_rating, config.max_rating
            )));
        }
    }
    Ok(department)
}

/// Stores a review of `subject` with its ratings.
///
/// # Errors
///
/// `422` for an unknown department or criterion or a value out of range; otherwise when the
/// database fails.
pub async fn add_review(subject: &Subject, input: Input) -> laravel::Result<Reviewed> {
    let department = check(&input)?;
    let approved = input.approved.unwrap_or(config().approve_by_default);
    laravel::db::transaction(async |_| {
        let review = create!(Review {
            reviewable_type: subject.table.clone(),
            reviewable_id: subject.id.clone(),
            user_id: input.user_id.clone(),
            review: input.review.clone(),
            department: department.clone(),
            recommend: input.recommend,
            approved,
        })
        .await?;
        let mut reviewed = Reviewed {
            review,
            ratings: Vec::new(),
        };
        set_ratings(&mut reviewed, &input.ratings).await?;
        Ok(reviewed)
    })
    .await
}

/// Changes a review's text, department, recommendation, approval (when set) and ratings: the
/// given keys are set, the others kept.
///
/// # Errors
///
/// `404` for an unknown review, `422` as [`add_review`], or a database failure.
pub async fn update_review(id: i64, input: Input) -> laravel::Result<Reviewed> {
    let department = check(&input)?;
    laravel::db::transaction(async |_| {
        let mut reviewed = find(id).await?.ok_or_else(|| laravel::abort(404))?;
        let update = Review::query()
            .filter(Review::id.eq(id))
            .update()
            .review(input.review.clone())
            .department(department.clone())
            .recommend(input.recommend);
        match input.approved {
            Some(approved) => update.approved(approved).await?,
            None => update.await?,
        };
        set_ratings(&mut reviewed, &input.ratings).await?;
        reviewed.review = Review::find(id).await?.ok_or_else(|| laravel::abort(404))?;
        Ok(reviewed)
    })
    .await
}

async fn set_ratings(
    reviewed: &mut Reviewed,
    ratings: &BTreeMap<String, i64>,
) -> laravel::Result<()> {
    for (key, value) in ratings {
        if let Some(existing) = reviewed.ratings.iter_mut().find(|r| &r.key == key) {
            Rating::query()
                .filter(Rating::id.eq(existing.id))
                .update()
                .value(*value)
                .await?;
            existing.value = *value;
            continue;
        }
        let rating = create!(Rating {
            review_id: reviewed.review.id,
            key: key.clone(),
            value: *value,
        })
        .await?;
        reviewed.ratings.push(rating);
    }
    Ok(())
}

async fn with_ratings(reviews: Vec<Review>) -> laravel::Result<Vec<Reviewed>> {
    let ids: Vec<i64> = reviews.iter().map(|r| r.id).collect();
    let mut ratings = Rating::query()
        .filter(Rating::review_id.is_in(ids))
        .order_by(Rating::id)
        .get()
        .await?;
    Ok(reviews
        .into_iter()
        .map(|review| {
            let (mine, rest) = ratings.drain(..).partition(|r| r.review_id == review.id);
            ratings = rest;
            Reviewed {
                review,
                ratings: mine,
            }
        })
        .collect())
}

/// A review with its ratings.
///
/// # Errors
///
/// Fails when the query fails.
pub async fn find(id: i64) -> laravel::Result<Option<Reviewed>> {
    let Some(review) = Review::find(id).await? else {
        return Ok(None);
    };
    Ok(with_ratings(vec![review]).await?.pop())
}

/// Approves or unapproves a review.
///
/// # Errors
///
/// Fails when the database fails.
pub async fn approve(id: i64, approved: bool) -> laravel::Result<()> {
    Review::query()
        .filter(Review::id.eq(id))
        .update()
        .approved(approved)
        .await?;
    Ok(())
}

/// Deletes a review and its ratings.
///
/// # Errors
///
/// Fails when the database fails.
pub async fn delete_review(id: i64) -> laravel::Result<()> {
    laravel::db::transaction(async |_| {
        Rating::query()
            .filter(Rating::review_id.eq(id))
            .delete()
            .await?;
        Review::query().filter(Review::id.eq(id)).delete().await?;
        Ok(())
    })
    .await
}

/// Narrows [`reviews`], [`count`] and the averages.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// `None` = every review.
    pub approved: Option<bool>,
    /// `None` = every department.
    pub department: Option<String>,
}

impl Filter {
    /// Approved reviews, the ones the averages usually want.
    #[must_use]
    pub const fn approved() -> Self {
        Self {
            approved: Some(true),
            department: None,
        }
    }

    fn condition(&self, subject: &Subject) -> Condition {
        let mut condition = Review::reviewable_type.eq(subject.table.clone())
            & Review::reviewable_id.eq(subject.id.clone());
        if let Some(approved) = self.approved {
            condition &= Review::approved.eq(approved);
        }
        if let Some(department) = &self.department {
            condition &= Review::department.eq(department.clone());
        }
        condition
    }
}

/// The reviews of `subject` matching `filter`, with their ratings, newest first.
///
/// # Errors
///
/// Fails when the query fails.
pub async fn reviews(subject: &Subject, filter: &Filter) -> laravel::Result<Vec<Reviewed>> {
    let reviews = Review::query()
        .filter(filter.condition(subject))
        .order_by(Review::created_at.desc())
        .order_by(Review::id.desc())
        .get()
        .await?;
    with_ratings(reviews).await
}

/// How many reviews of `subject` match `filter`.
///
/// # Errors
///
/// Fails when the query fails.
pub async fn count(subject: &Subject, filter: &Filter) -> laravel::Result<u64> {
    Review::query()
        .filter(filter.condition(subject))
        .count()
        .await
}

async fn values(
    subject: &Subject,
    filter: &Filter,
    key: Option<&str>,
) -> laravel::Result<Vec<Rating>> {
    Ok(reviews(subject, filter)
        .await?
        .into_iter()
        .flat_map(|r| r.ratings)
        .filter(|r| key.is_none_or(|k| r.key == k))
        .collect())
}

/// The mean value given to `key` (`None` = every key, the overall average) by the reviews of
/// `subject` matching `filter`; `None` when no rating matched.
///
/// # Errors
///
/// Fails when the query fails.
pub async fn average_rating(
    subject: &Subject,
    key: Option<&str>,
    filter: &Filter,
) -> laravel::Result<Option<f64>> {
    Ok(mean(
        values(subject, filter, key)
            .await?
            .into_iter()
            .map(|r| r.value),
    ))
}

/// The mean value of each key over the reviews of `subject` matching `filter`.
///
/// # Errors
///
/// Fails when the query fails.
pub async fn averages(
    subject: &Subject,
    filter: &Filter,
) -> laravel::Result<BTreeMap<String, f64>> {
    let mut by_key: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for rating in values(subject, filter, None).await? {
        by_key.entry(rating.key).or_default().push(rating.value);
    }
    Ok(by_key
        .into_iter()
        .filter_map(|(key, values)| Some((key, mean(values.into_iter())?)))
        .collect())
}

/// How many ratings of `key` (`None` = every key) each value got, over the reviews of `subject`
/// matching `filter`.
///
/// # Errors
///
/// Fails when the query fails.
pub async fn distribution(
    subject: &Subject,
    key: Option<&str>,
    filter: &Filter,
) -> laravel::Result<BTreeMap<i64, u64>> {
    let mut out = BTreeMap::new();
    for rating in values(subject, filter, key).await? {
        *out.entry(rating.value).or_default() += 1;
    }
    Ok(out)
}

/// Registers the `reviews` and `ratings` migration and [`ReviewRateableConfig`].
#[derive(Default)]
pub struct ReviewRateableServiceProvider {
    departments: Vec<(String, Vec<Criterion>)>,
}

impl ReviewRateableServiceProvider {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds (or replaces) a department and the criteria it rates.
    #[must_use]
    pub fn department(mut self, name: impl Into<String>, criteria: Vec<Criterion>) -> Self {
        self.departments.push((name.into(), criteria));
        self
    }
}

impl ServiceProvider for ReviewRateableServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let mut rateable = ReviewRateableConfig::default();
        rateable.min_rating = env
            .get("REVIEW_RATEABLE_MIN_RATING")
            .unwrap_or(rateable.min_rating);
        rateable.max_rating = env
            .get("REVIEW_RATEABLE_MAX_RATING")
            .unwrap_or(rateable.max_rating);
        rateable.approve_by_default = env.get("REVIEW_RATEABLE_APPROVED_REVIEW").unwrap_or(false);
        rateable
            .departments
            .extend(self.departments.iter().cloned());
        config.set(rateable);
    }

    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
    }
}

laravel::db::migrations!(fn migrations = "database/migrations");
