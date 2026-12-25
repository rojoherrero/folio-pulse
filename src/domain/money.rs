/// Formats a EUR amount with thousands separators and two decimals (e.g. "€12,450.75").
pub fn format_eur(amount: f64) -> String {
    let negative = amount < -0.004;
    let abs = amount.abs();
    let formatted = format_with_thousands(abs, 2);
    if negative {
        format!("-€{formatted}")
    } else {
        format!("€{formatted}")
    }
}

/// Formats a EUR delta with explicit '+' or '-' sign (e.g. "+€320.50", "-€45.10").
pub fn format_signed_eur(amount: f64) -> String {
    if amount > 0.004 {
        format!("+€{}", format_with_thousands(amount, 2))
    } else if amount < -0.004 {
        format!("-€{}", format_with_thousands(amount.abs(), 2))
    } else {
        "€0.00".to_string()
    }
}

/// Formats a percentage with explicit '+' or '-' sign (e.g. "+8.42%", "-1.15%").
pub fn format_signed_pct(pct: f64) -> String {
    if pct > 0.004 {
        format!("+{pct:.2}%")
    } else if pct < -0.004 {
        format!("{pct:.2}%")
    } else {
        "0.00%".to_string()
    }
}

/// Formats asset quantity cleanly: keeps up to 6 significant fractional digits for crypto/fractional shares.
pub fn format_quantity(qty: f64) -> String {
    if (qty - qty.round()).abs() < 1e-6 {
        format!("{}", qty.round() as i64)
    } else if qty.abs() < 1.0 {
        let s = format!("{qty:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        let s = format!("{qty:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Validates structural ISIN format (2 ASCII letters + 9 alphanumerics + 1 digit = 12 chars).
pub fn is_valid_isin_format(input: &str) -> bool {
    let s = input.trim();
    if s.len() != 12 {
        return false;
    }
    let bytes = s.as_bytes();
    bytes[0].is_ascii_alphabetic()
        && bytes[1].is_ascii_alphabetic()
        && bytes[2..11].iter().all(|b| b.is_ascii_alphanumeric())
        && bytes[11].is_ascii_digit()
}

fn format_with_thousands(value: f64, decimals: usize) -> String {
    let raw = format!("{value:.decimals$}");
    let mut parts = raw.split('.');
    let int_part = parts.next().unwrap_or("0");
    let frac_part = parts.next();

    let mut out = String::with_capacity(int_part.len() + int_part.len() / 3 + 4);
    for (idx, ch) in int_part.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let grouped: String = out.chars().rev().collect();
    match frac_part {
        Some(f) => format!("{grouped}.{f}"),
        None => grouped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_eur_and_percentages() {
        assert_eq!(format_eur(0.0), "€0.00");
        assert_eq!(format_eur(12450.75), "€12,450.75");
        assert_eq!(format_eur(-98.4), "-€98.40");
        assert_eq!(format_signed_eur(1500.5), "+€1,500.50");
        assert_eq!(format_signed_eur(-12.34), "-€12.34");
        assert_eq!(format_signed_pct(5.126), "+5.13%");
        assert_eq!(format_signed_pct(-0.45), "-0.45%");
    }

    #[test]
    fn validates_isin_format() {
        assert!(is_valid_isin_format("IE00B4L5Y983"));
        assert!(is_valid_isin_format("LU0290358497"));
        assert!(is_valid_isin_format("DE000A0S9GB0"));
        assert!(!is_valid_isin_format("BTC"));
        assert!(!is_valid_isin_format("123456789012"));
    }

    #[test]
    fn formats_quantities_compactly() {
        assert_eq!(format_quantity(10.0), "10");
        assert_eq!(format_quantity(0.025), "0.025");
        assert_eq!(format_quantity(12.3450), "12.345");
    }
}
