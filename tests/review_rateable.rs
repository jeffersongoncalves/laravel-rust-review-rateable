use std::collections::BTreeMap;

use laravel::config::Env;
use laravel::testing::prelude::*;
use laravel_rust_review_rateable::{
    Criterion, Filter, Input, ReviewRateableServiceProvider, Subject, add_review, approve,
    average_rating, averages, count, delete_review, distribution, reviews, update_review,
};

fn app(db: &str, extra: &[(&str, &str)]) -> Application {
    let database = format!("sqlite://target/review-rateable-{db}.sqlite?mode=rwc");
    let mut env = vec![
        ("APP_ENV", "testing"),
        ("DB_CONNECTION", "primary"),
        ("DATABASE_URL", database.as_str()),
    ];
    env.extend_from_slice(extra);
    Application::configure()
        .replace_env(Env::from_iter(env))
        .with_providers(|providers| {
            providers.add(
                ReviewRateableServiceProvider::new()
                    .department("sales", vec![Criterion::new("speed", "Speed")]),
            );
        })
        .refresh_database()
        .create()
}

fn ratings(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect()
}

#[tokio::test]
async fn add_update_and_averages() -> laravel::Result<()> {
    let app = app("averages", &[]);
    app.scope(async || {
        let product = Subject::new("products", 7);
        let a = add_review(
            &product,
            Input {
                user_id: Some("1".into()),
                review: Some("great".into()),
                recommend: true,
                approved: Some(true),
                ratings: ratings(&[("overall", 5), ("quality", 4)]),
                ..Input::default()
            },
        )
        .await?;
        assert_eq!(a.review.department, "default");
        assert_eq!(a.ratings.len(), 2);
        let b = add_review(
            &product,
            Input {
                ratings: ratings(&[("overall", 2)]),
                ..Input::default()
            },
        )
        .await?;
        assert!(!b.review.approved, "approved by default");
        add_review(
            &Subject::new("products", 8),
            Input {
                approved: Some(true),
                ratings: ratings(&[("overall", 1)]),
                ..Input::default()
            },
        )
        .await?;

        let all = Filter::default();
        let ok = Filter::approved();
        assert_eq!(
            average_rating(&product, Some("overall"), &ok).await?,
            Some(5.0)
        );
        assert_eq!(
            average_rating(&product, Some("overall"), &all).await?,
            Some(3.5)
        );
        assert_eq!(average_rating(&product, None, &ok).await?, Some(4.5));
        assert_eq!(average_rating(&product, Some("price"), &all).await?, None);
        assert_eq!(count(&product, &ok).await?, 1);

        // Update keeps unlisted keys, changes listed ones, approves.
        let b = update_review(
            b.review.id,
            Input {
                approved: Some(true),
                ratings: ratings(&[("overall", 4), ("price", 3)]),
                ..Input::default()
            },
        )
        .await?;
        assert_eq!(b.rating("overall"), Some(4));
        assert_eq!(b.ratings.len(), 2);
        assert!(b.review.approved);
        let avgs = averages(&product, &ok).await?;
        assert_eq!(
            (avgs["overall"], avgs["price"], avgs["quality"]),
            (4.5, 3.0, 4.0)
        );
        let dist = distribution(&product, Some("overall"), &all).await?;
        assert_eq!((dist[&5], dist[&4]), (1, 1));

        delete_review(a.review.id).await?;
        let left = reviews(&product, &all).await?;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].review.id, b.review.id);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn validation_and_departments() -> laravel::Result<()> {
    let app = app(
        "validation",
        &[
            ("REVIEW_RATEABLE_APPROVED_REVIEW", "true"),
            ("REVIEW_RATEABLE_MAX_RATING", "10"),
        ],
    );
    app.scope(async || {
        let shop = Subject::new("shops", "abc");
        for input in [
            Input {
                department: Some("nope".into()),
                ..Input::default()
            },
            Input {
                ratings: ratings(&[("speed", 3)]), // not in default
                ..Input::default()
            },
            Input {
                ratings: ratings(&[("overall", 0)]),
                ..Input::default()
            },
            Input {
                ratings: ratings(&[("overall", 11)]),
                ..Input::default()
            },
        ] {
            assert!(add_review(&shop, input.clone()).await.is_err(), "{input:?}");
        }
        let sales = add_review(
            &shop,
            Input {
                department: Some("sales".into()),
                ratings: ratings(&[("speed", 9)]),
                ..Input::default()
            },
        )
        .await?;
        assert!(sales.review.approved);
        let by_department = Filter {
            department: Some("sales".into()),
            ..Filter::default()
        };
        assert_eq!(reviews(&shop, &by_department).await?.len(), 1);
        approve(sales.review.id, false).await?;
        assert_eq!(count(&shop, &Filter::approved()).await?, 0);
        Ok(())
    })
    .await
}
