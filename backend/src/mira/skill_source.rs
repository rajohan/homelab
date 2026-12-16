pub fn valid_path(path: &str) -> bool {
    path.len() <= 200
        && path.split('/').all(|p| {
            !p.is_empty()
                && !matches!(p, "." | "..")
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        })
}

pub fn version(value: &str) -> bool {
    value.len() <= 40
        && value.split('.').count() == 3
        && value
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}
