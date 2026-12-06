//! `unit-ref` on video: a group and an item are whole numbers; an absolute number only rides
//! along an episode (`plugins.md` rule 31).
use super::imports::host_err;
use super::runtime::{HostError, fliks::plugin::types as t};

fn whole(n: f64, what: &str) -> Result<u32, HostError> {
    if n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&n) {
        Ok(n as u32)
    } else {
        Err(host_err(
            "ERR_VALIDATION",
            format!("unit {what} {n} is not a whole number"),
        ))
    }
}

/// The season and episode numbers a unit names; an item needs its group.
pub fn video(u: Option<&t::UnitRef>) -> Result<(Option<u32>, Option<u32>), HostError> {
    let Some(u) = u else {
        return Ok((None, None));
    };
    if u.absolute.is_some() && (u.group.is_none() || u.number.is_none()) {
        return Err(host_err(
            "ERR_VALIDATION",
            "an absolute unit number needs its season and episode",
        ));
    }
    if u.label.is_some() && u.number.is_none() {
        return Err(host_err("ERR_VALIDATION", "a unit label needs its number"));
    }
    let end = u.end_number.map(|n| whole(n, "end-number")).transpose()?;
    let number = u.number.map(|n| whole(n, "number")).transpose()?;
    if number.is_some() && u.group.is_none() {
        return Err(host_err("ERR_VALIDATION", "a unit number needs its group"));
    }
    match (number, end) {
        (None, Some(_)) => {
            return Err(host_err(
                "ERR_VALIDATION",
                "a unit end-number needs its number",
            ));
        }
        (Some(n), Some(e)) if e < n => {
            return Err(host_err(
                "ERR_VALIDATION",
                "a unit end-number is below its number",
            ));
        }
        _ => {}
    }
    Ok((u.group, number))
}

/// The unit of a season and an episode; none is the whole work.
pub fn unit_ref(group: Option<i32>, number: Option<i32>) -> Option<t::UnitRef> {
    (group.is_some() || number.is_some()).then(|| t::UnitRef {
        group: group.map(|g| g as u32),
        number: number.map(f64::from),
        end_number: None,
        label: None,
        absolute: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(group: Option<u32>, number: Option<f64>) -> t::UnitRef {
        t::UnitRef {
            group,
            number,
            end_number: None,
            label: None,
            absolute: None,
        }
    }

    #[test]
    fn video_units_are_whole_and_grouped() {
        assert_eq!(video(None).unwrap(), (None, None));
        assert_eq!(video(Some(&unit(Some(2), None))).unwrap(), (Some(2), None));
        assert_eq!(
            video(Some(&unit(Some(2), Some(5.0)))).unwrap(),
            (Some(2), Some(5))
        );
        for bad in [unit(Some(1), Some(1.5)), unit(None, Some(3.0))] {
            assert_eq!(video(Some(&bad)).unwrap_err().code, "ERR_VALIDATION");
        }
        let absolute = t::UnitRef {
            absolute: Some(1050.0),
            ..unit(None, None)
        };
        assert_eq!(video(Some(&absolute)).unwrap_err().code, "ERR_VALIDATION");
        let echoed = t::UnitRef {
            absolute: Some(49.0),
            ..unit(Some(3), Some(1.0))
        };
        assert_eq!(video(Some(&echoed)).unwrap(), (Some(3), Some(1)));
        let label_only = t::UnitRef {
            label: Some("1A".into()),
            ..unit(Some(1), None)
        };
        assert!(video(Some(&label_only)).is_err());
        let labelled = t::UnitRef {
            label: Some("5".into()),
            ..unit(Some(2), Some(5.0))
        };
        assert_eq!(video(Some(&labelled)).unwrap(), (Some(2), Some(5)));
        let end = t::UnitRef {
            end_number: Some(0.5),
            ..unit(Some(1), Some(1.0))
        };
        assert!(video(Some(&end)).is_err());
        let range = |group, number, end| t::UnitRef {
            end_number: end,
            ..unit(group, number)
        };
        assert_eq!(
            video(Some(&range(Some(1), Some(2.0), Some(4.0)))).unwrap(),
            (Some(1), Some(2))
        );
        for bad in [
            range(Some(1), None, Some(4.0)),
            range(None, None, Some(4.0)),
            range(Some(1), Some(4.0), Some(2.0)),
        ] {
            assert_eq!(video(Some(&bad)).unwrap_err().code, "ERR_VALIDATION");
        }
    }

    #[test]
    fn unit_ref_of_a_whole_work_is_none() {
        assert!(unit_ref(None, None).is_none());
        let u = unit_ref(Some(1), Some(2)).unwrap();
        assert_eq!((u.group, u.number), (Some(1), Some(2.0)));
    }
}
