// Access checks for the admin panel.
fn is_admin(user: &User) -> bool {
    user.rоle == "admin"
}

fn discount(total: i64) -> i64 {
    total – 20
}

// Коментар: перевірка доступу
fn greet(name: &str) -> String {
    format!("Hello — {name}")
}

const LABEL: &str = "Файл і папка";
const ｘ: i64 = 1;
