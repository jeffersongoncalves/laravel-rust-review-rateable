![Laravel Rust Review Rateable](banners/laravel-rust-review-rateable.png)

# Laravel Rust Review Rateable

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-review-rateable?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-review-rateable/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-review-rateable/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-review-rateable/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-review-rateable?style=flat-square)](LICENSE.md)

Reviews with ratings on several criteria for any model of a [Laravel for Rust](https://laravel.com/rust/docs) app: a review per user with a text, a department, a recommendation and an approval flag, one rating per criterion, and averages per criterion, department or overall.

A Rust take on [codebyray/laravel-review-rateable](https://github.com/codebyray/laravel-review-rateable), the base of [filament-review-rateable](https://github.com/jeffersongoncalves/filament-review-rateable). Same design as [laravel-go-review-rateable](https://github.com/jeffersongoncalves/laravel-go-review-rateable).

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
jeffersongoncalves-laravel-rust-review-rateable = "0.1"
```

```rust
use laravel_rust_review_rateable::{Criterion, ReviewRateableServiceProvider};

providers.add(
    ReviewRateableServiceProvider::new()
        .department("sales", vec![Criterion::new("speed", "Speed")]),
);
```

| Env | Default | |
|---|---|---|
| `REVIEW_RATEABLE_MIN_RATING` | `1` | lowest value |
| `REVIEW_RATEABLE_MAX_RATING` | `5` | highest value |
| `REVIEW_RATEABLE_APPROVED_REVIEW` | `false` | approve new reviews that don't say |

The `default` department rates `overall`, `customer_service`, `quality` and `price`. A review's ratings must use its department's criteria.

## Usage

The reviewed model is a `Subject`: its table (stored as `reviewable_type`) and its id.

```rust
use laravel_rust_review_rateable::*;

let product = Subject::of::<Product>(product.id);
let reviewed = add_review(&product, Input {
    user_id: Some(user.id.to_string()),
    review: Some("Great".into()),
    recommend: true,
    ratings: [("overall".into(), 5), ("quality".into(), 4)].into(),
    ..Input::default()
}).await?;                                                  // Reviewed { review, ratings }

update_review(reviewed.review.id, Input { approved: Some(true), ..Input::default() }).await?;
approve(id, true).await?;
delete_review(id).await?;

reviews(&product, &Filter::approved()).await?;              // newest first, with ratings
count(&product, &Filter::default()).await?;
average_rating(&product, Some("overall"), &Filter::approved()).await?; // None without ratings
average_rating(&product, None, &Filter::approved()).await?;            // every key
averages(&product, &Filter::approved()).await?;            // per key
distribution(&product, Some("overall"), &Filter::default()).await?;   // value -> count
```

`Filter { approved, department }` narrows every query. `update_review` sets the given ratings and keeps the others.

## Errors

Invalid input (unknown department or criterion, value out of range) is a `422` error; an unknown review on update a `404`; database failures come back as `Err`.

## Testing

```bash
cargo test
```

## License

MIT. See [LICENSE.md](LICENSE.md).
