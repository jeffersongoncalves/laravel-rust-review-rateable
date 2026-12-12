use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("reviews", |table| {
            table.id();
            table.string("reviewable_type");
            table.string("reviewable_id");
            table.string("user_id").nullable().index();
            table.text("review").nullable();
            table.string("department").default("default");
            table.boolean("recommend").default(false);
            table.boolean("approved").default(false);
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.index(["reviewable_type", "reviewable_id"]);
        })
        .await?;
    tx.schema()
        .create("ratings", |table| {
            table.id();
            table
                .foreign_id("review_id")
                .references("reviews")
                .cascade_on_delete();
            table.string("key");
            table.integer("value");
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.unique(["review_id", "key"]);
        })
        .await
}
