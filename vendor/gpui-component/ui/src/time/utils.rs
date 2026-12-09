use jiff::{ToSpan, civil::Date};

pub(crate) type MonthDays = [[Option<Date>; 7]; 5];

pub(crate) fn days_in_month(year: i32, month: u32) -> MonthDays {
    let first = i16::try_from(year)
        .ok()
        .zip(i8::try_from(month).ok())
        .and_then(|(year, month)| Date::new(year, month, 1).ok());
    let Some(first) = first else {
        return [[None; 7]; 5];
    };

    // A five-row Sunday-first grid may include dates from neighboring months.
    // Leave cells blank only when a neighboring date is outside Jiff's range.
    let start_weekday = i32::from(first.weekday().to_sunday_zero_offset());
    std::array::from_fn(|week| {
        std::array::from_fn(|weekday| {
            let days = (week * 7 + weekday) as i32 - start_weekday;
            first.checked_add(days.days()).ok()
        })
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Date, date};

    use super::days_in_month;

    #[test]
    fn range_boundaries_keep_empty_cells() {
        let first = Date::MIN;
        let days = days_in_month(i32::from(first.year()), 1);
        let weekday = first.weekday().to_sunday_zero_offset() as usize;
        assert!(days[0][..weekday].iter().all(Option::is_none));
        assert_eq!(days[0][weekday], Some(first));
        assert_eq!(
            days_in_month(i32::from(Date::MAX.year()) + 1, 1),
            [[None; 7]; 5]
        );
    }

    #[test]
    fn test_days() {
        #[track_caller]
        fn assert_case(date: Date, expected: Vec<&str>) {
            let out = days_in_month(i32::from(date.year()), date.month() as u32)
                .iter()
                .map(|week| {
                    week.iter()
                        .map(|d| {
                            let d = d.unwrap();
                            if d.year() == date.year() && d.month() == date.month() {
                                format!("{:2}", d.day())
                            } else if d.year() == date.year() {
                                format!("{}-{}", d.month(), d.day())
                            } else {
                                format!("{}-{}-{}", d.year(), d.month(), d.day())
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("|")
                })
                .collect::<Vec<_>>();

            assert_eq!(out, expected);
        }

        assert_case(
            date(2024, 8, 1),
            vec![
                "7-28|7-29|7-30|7-31| 1| 2| 3",
                " 4| 5| 6| 7| 8| 9|10",
                "11|12|13|14|15|16|17",
                "18|19|20|21|22|23|24",
                "25|26|27|28|29|30|31",
            ],
        );
        assert_case(
            date(2025, 1, 1),
            vec![
                "2024-12-29|2024-12-30|2024-12-31| 1| 2| 3| 4",
                " 5| 6| 7| 8| 9|10|11",
                "12|13|14|15|16|17|18",
                "19|20|21|22|23|24|25",
                "26|27|28|29|30|31|2-1",
            ],
        );

        assert_case(
            date(2024, 2, 1),
            vec![
                "1-28|1-29|1-30|1-31| 1| 2| 3",
                " 4| 5| 6| 7| 8| 9|10",
                "11|12|13|14|15|16|17",
                "18|19|20|21|22|23|24",
                "25|26|27|28|29|3-1|3-2",
            ],
        );
        assert_case(
            date(2023, 2, 20),
            vec![
                "1-29|1-30|1-31| 1| 2| 3| 4",
                " 5| 6| 7| 8| 9|10|11",
                "12|13|14|15|16|17|18",
                "19|20|21|22|23|24|25",
                "26|27|28|3-1|3-2|3-3|3-4",
            ],
        );
    }
}
