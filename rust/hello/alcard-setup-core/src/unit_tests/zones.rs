use super::*;

#[test]
fn order_uses_current_signed_offset_then_name() {
    let names = [
        "Asia/Kathmandu",
        "America/New_York",
        "Etc/UTC",
        "America/Lima",
        "Pacific/Honolulu",
        "Asia/Kolkata",
        "Missing/Zone",
    ];
    let list = |now| Zones::at(names.map(String::from).to_vec(), "Etc/UTC", now);
    let winter = list(1_704_067_200);
    assert_eq!(
        winter.labels().collect::<Vec<_>>(),
        [
            "(UTC-10:00) Pacific/Honolulu",
            "(UTC-05:00) America/Lima",
            "(UTC-05:00) America/New_York",
            "(UTC+00:00) Etc/UTC",
            "(UTC+05:30) Asia/Kolkata",
            "(UTC+05:45) Asia/Kathmandu",
            "Missing/Zone"
        ]
    );
    assert_eq!(winter.name(), Some("Etc/UTC"));
    assert_eq!(
        list(1_719_792_000).labels().nth(2),
        Some("(UTC-04:00) America/New_York")
    );
}
