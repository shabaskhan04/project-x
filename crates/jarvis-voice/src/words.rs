fn number(n: usize) -> String {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    if n < 20 {
        return SMALL[n].into();
    }
    let (base, d) = match n {
        20..=99 => (
            [
                "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty",
                "ninety",
            ][n / 10]
                .to_string(),
            10,
        ),
        100..=999 => (format!("{} hundred", number(n / 100)), 100),
        _ => (format!("{} thousand", number(n / 1000)), 1000),
    };
    if n.is_multiple_of(d) {
        base
    } else {
        format!("{base} {}", number(n % d))
    }
}
fn word(s: &str) -> String {
    if let Some(url) = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
    {
        return url.replace('.', " dot ").replace('/', " slash ");
    }
    if s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' && s.is_ascii() {
        if let (Ok(y), Ok(m), Ok(d)) = (
            s[..4].parse::<usize>(),
            s[5..7].parse::<usize>(),
            s[8..].parse::<usize>(),
        ) {
            if (1..=12).contains(&m) && (1..=31).contains(&d) {
                let month = [
                    "",
                    "January",
                    "February",
                    "March",
                    "April",
                    "May",
                    "June",
                    "July",
                    "August",
                    "September",
                    "October",
                    "November",
                    "December",
                ][m];
                let year = if y % 100 >= 10 {
                    format!("{} {}", number(y / 100), number(y % 100))
                } else {
                    number(y)
                };
                return format!("{month} {} {year}", number(d));
            }
        }
    }
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && digits <= 6 {
        if let Ok(n) = s[..digits].parse() {
            return format!(
                "{}{}",
                number(n),
                if digits < s.len() {
                    format!(" {}", word(&s[digits..]))
                } else {
                    String::new()
                }
            );
        }
    }
    match s {
        "kg" => "kilograms",
        "km" => "kilometers",
        "cm" => "centimeters",
        "mg" => "milligrams",
        "ml" => "milliliters",
        "°C" => "degrees Celsius",
        _ if (2..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_uppercase()) => {
            return s
                .chars()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        }
        _ => s,
    }
    .into()
}
pub fn normalize(s: &str) -> String {
    s.split_whitespace().map(word).collect::<Vec<_>>().join(" ")
}
