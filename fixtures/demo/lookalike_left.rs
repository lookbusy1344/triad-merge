// Access checks for the admin panel: don’t skip them.
fn is_аdmin(user: &User) -> bool {
    user.role == "admin"
}

fn discount(total: i64) -> i64 {
    total − 10
}

// Коментар: перевірка доступу
fn greet(name: &str) -> String {
    format!("Hello, {name}")
}

const LABEL: &str = "Файл і папка";
const X: i64 = 1;
