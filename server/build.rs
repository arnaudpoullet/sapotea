fn main() {
    // `sqlx::migrate!` and `rust_i18n` embed these at compile time.
    println!("cargo::rerun-if-changed=../migrations");
    println!("cargo::rerun-if-changed=locales");
}
