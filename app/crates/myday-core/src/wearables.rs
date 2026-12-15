//! Which watch, ring or band shares with Apple Health. Health tells the iPhone app which app or
//! device wrote each sample; this turns that into a brand, so MyDay can say "We see your Garmin"
//! or, when it sees none, point to the guides on how to share one with Health. Known by the
//! app's id and name (names can be localized, ids cannot, so both are checked). The iPhone's own
//! samples and apps that are not a wearable's (Strava, a sleep app) are not a device.

/// A wearable brand, and the slug of its guide on trymyday.com/guides/ when there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Brand {
    pub name: &'static str,
    pub guide: Option<&'static str>,
}

const fn b(name: &'static str, guide: Option<&'static str>) -> Brand {
    Brand { name, guide }
}

pub const APPLE_WATCH: Brand = b("Apple Watch", None);

/// Brands with a guide, in the order the "Don't see your device?" list shows them.
pub const GUIDED: [Brand; 7] = [
    b("Garmin", Some("garmin")),
    b("Whoop", Some("whoop")),
    b("Oura", Some("oura")),
    b("Coros", Some("coros")),
    b("Fitbit", Some("fitbit")),
    b("Xiaomi", Some("xiaomi")),
    b("Huawei", Some("huawei")),
];

/// The brand of a Health source, or None for the iPhone itself and apps that are not a wearable's.
/// `bundle` is the app id, `name` the app's name, `product` the model of the newest sample.
pub fn brand(bundle: &str, name: &str, product: Option<&str>) -> Option<Brand> {
    if product.is_some_and(|p| p.starts_with("Watch")) {
        return Some(APPLE_WATCH);
    }
    let id = bundle.to_ascii_lowercase();
    let n = name.to_lowercase();
    // Apple's own sources other than a Watch: this iPhone (steps, Sleep Focus).
    if id.starts_with("com.apple.") {
        return None;
    }
    let has = |k: &str| id.contains(k) || n.contains(k);
    let guided = |slug: &str| GUIDED.iter().copied().find(|g| g.guide == Some(slug));
    if has("garmin") {
        return guided("garmin");
    }
    if has("whoop") {
        return guided("whoop");
    }
    if id.contains("ouraring") || n == "oura" || n.starts_with("oura ") {
        return guided("oura");
    }
    if has("coros") {
        return guided("coros");
    }
    if has("fitbit") || n == "google health" {
        return guided("fitbit");
    }
    // Zepp Life (com.huami.midong, once Mi Fit) is the Mi Band's app; plain Zepp is Amazfit's.
    if has("xiaomi") || n.starts_with("mi fit") || id.contains("huami.midong") || n.contains("zepp life") {
        return guided("xiaomi");
    }
    if has("huawei") {
        return guided("huawei");
    }
    for (k, brand) in [
        ("zepp", "Amazfit"),
        ("amazfit", "Amazfit"),
        ("huami", "Amazfit"),
        ("polar", "Polar"),
        ("withings", "Withings"),
        ("suunto", "Suunto"),
        ("ultrahuman", "Ultrahuman"),
        ("samsung", "Samsung"),
    ] {
        if has(k) {
            return Some(b(brand, None));
        }
    }
    None
}

/// One app or device that writes to Health, with the end of its newest sleep sample (Unix ms),
/// if it wrote any sleep lately.
#[derive(Debug, Clone, Copy)]
pub struct SleepSource<'a> {
    pub bundle: &'a str,
    pub name: &'a str,
    pub product: Option<&'a str>,
    pub sleep_last: Option<i64>,
}

/// Why last night's sleep is not in Health yet, as far as the phone can tell. A wearable's app
/// (Garmin Connect, Whoop) sends the night to Health when iOS lets it run in the background,
/// which takes Background App Refresh: for that app by default, and for the whole phone when
/// MyDay itself is refused it (the main switch is off, or Low Power Mode holds it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LateCause {
    WearableApp,
    LowPower,
    RefreshOff,
    RefreshRestricted,
}

/// The late-night notice: whose night is missing, the app that sends it, and the likely cause.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LateSleep {
    pub brand: String,
    /// The brand's guide on trymyday.com/guides/, if it has one.
    pub guide: Option<String>,
    /// The wearable's app as Health names it ("Connect").
    pub app: String,
    pub cause: LateCause,
}

/// From when in the day a missing night is late: 10:00, late morning.
pub const LATE_FROM: i64 = 10 * crate::model::HOUR;
/// A sleep sample that ended after 18:00 yesterday is last night's.
const NIGHT_FROM: i64 = 6 * crate::model::HOUR;
/// A wearable that wrote no sleep for this long is no longer worn at night: nothing to wait for.
const WORN_WITHIN: i64 = 4 * 24 * crate::model::HOUR;

/// Whether to say that last night's sleep is late, and why. Only when a wearable's own app is a
/// known source of sleep (an Apple Watch writes to Health itself, so it has no app to wait for),
/// it wrote a night in the last few days, it is late morning or later, and no source at all has
/// written sleep for last night. `midnight` is today's local midnight, `refresh` MyDay's own
/// Background App Refresh state ("available", "denied", "restricted").
pub fn late_sleep(sources: &[SleepSource], midnight: i64, now: i64, refresh: &str, low_power: bool) -> Option<LateSleep> {
    if now < midnight + LATE_FROM || sources.iter().any(|s| s.sleep_last.is_some_and(|t| t >= midnight - NIGHT_FROM)) {
        return None;
    }
    let (s, b, _) = sources
        .iter()
        .filter_map(|s| Some((s, brand(s.bundle, s.name, s.product).filter(|b| *b != APPLE_WATCH)?, s.sleep_last.filter(|t| now - t <= WORN_WITHIN)?)))
        .max_by_key(|x| x.2)?;
    let cause = match refresh {
        _ if low_power => LateCause::LowPower,
        "denied" => LateCause::RefreshOff,
        "restricted" => LateCause::RefreshRestricted,
        _ => LateCause::WearableApp,
    };
    Some(LateSleep { brand: b.name.into(), guide: b.guide.map(Into::into), app: s.name.trim().to_string(), cause })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HOUR;

    fn name(bundle: &str, n: &str, p: Option<&str>) -> Option<&'static str> {
        brand(bundle, n, p).map(|b| b.name)
    }

    /// Local midnight of the day the tests look at.
    const D: i64 = 1_796_684_400_000;

    fn src<'a>(bundle: &'a str, name: &'a str, product: Option<&'a str>, sleep_last: Option<i64>) -> SleepSource<'a> {
        SleepSource { bundle, name, product, sleep_last }
    }

    #[test]
    fn a_late_night_from_a_wearables_app_is_said_from_late_morning() {
        // Garmin Connect wrote the night before last at 07:10 yesterday; nothing since.
        let garmin = src("com.garmin.connect.mobile", "Connect", None, Some(D - 24 * HOUR + 7 * HOUR + 10 * 60_000));
        let iphone = src("com.apple.health.5F2A", "iPhone", Some("iPhone14,5"), None);
        let at = |h: i64| late_sleep(&[garmin, iphone], D, D + h * HOUR, "available", false);
        // Not before late morning: the watch may not have synced yet.
        assert_eq!(at(8), None);
        let n = at(11).unwrap();
        assert_eq!((n.brand.as_str(), n.guide.as_deref(), n.app.as_str(), n.cause), ("Garmin", Some("garmin"), "Connect", LateCause::WearableApp));
        // Still true in the evening.
        assert!(at(21).is_some());
    }

    #[test]
    fn no_notice_once_any_night_is_in_or_when_no_wearable_app_writes_sleep() {
        let noon = D + 12 * HOUR;
        let old = Some(D - 24 * HOUR + 7 * HOUR);
        // The night arrived (it ended at 07:20 today).
        let synced = src("com.garmin.connect.mobile", "Connect", None, Some(D + 7 * HOUR + 20 * 60_000));
        assert_eq!(late_sleep(&[synced], D, noon, "available", false), None);
        // The wearable is late, but the iPhone's own sleep schedule wrote last night.
        let garmin = src("com.garmin.connect.mobile", "Connect", None, old);
        let iphone = src("com.apple.health.5F2A", "iPhone", Some("iPhone14,5"), Some(D + 6 * HOUR));
        assert_eq!(late_sleep(&[garmin, iphone], D, noon, "available", false), None);
        // An Apple Watch has no app to wait for, and a sleep app is not a wearable.
        let watch = src("com.apple.health.81B1C2", "Lina's Apple Watch", Some("Watch7,1"), old);
        let cycle = src("com.northcube.sleepcycle", "Sleep Cycle", None, old);
        assert_eq!(late_sleep(&[watch, cycle], D, noon, "available", false), None);
        // A wearable that only writes steps, or that last wrote sleep a week ago, is not worn at night.
        let steps_only = src("com.garmin.connect.mobile", "Connect", None, None);
        assert_eq!(late_sleep(&[steps_only], D, noon, "available", false), None);
        let last_week = src("com.garmin.connect.mobile", "Connect", None, Some(D - 7 * 24 * HOUR));
        assert_eq!(late_sleep(&[last_week], D, noon, "available", false), None);
    }

    #[test]
    fn the_cause_is_the_phones_own_switch_when_myday_is_refused_too() {
        let noon = D + 12 * HOUR;
        let whoop = src("com.whoop.iphone", "WHOOP", None, Some(D - 24 * HOUR + 8 * HOUR));
        let cause = |refresh: &str, low: bool| late_sleep(&[whoop], D, noon, refresh, low).map(|n| n.cause);
        assert_eq!(cause("available", false), Some(LateCause::WearableApp));
        assert_eq!(cause("denied", false), Some(LateCause::RefreshOff));
        assert_eq!(cause("restricted", false), Some(LateCause::RefreshRestricted));
        // Low Power Mode is what refuses it, whatever the switch says.
        assert_eq!(cause("denied", true), Some(LateCause::LowPower));
        assert_eq!(cause("", false), Some(LateCause::WearableApp));
        // Two wearables: the one worn most recently is named.
        let oura = src("com.ouraring.oura", "Oura", None, Some(D - 48 * HOUR + 8 * HOUR));
        assert_eq!(late_sleep(&[oura, whoop], D, noon, "available", false).map(|n| n.brand), Some("Whoop".into()));
    }

    #[test]
    fn apple_devices() {
        assert_eq!(name("com.apple.health.81B1C2", "Ayadi's Apple Watch", Some("Watch7,1")), Some("Apple Watch"));
        assert_eq!(name("com.apple.health.5F2A", "Ayadi's iPhone", Some("iPhone14,5")), None);
        assert_eq!(name("com.apple.health.5F2A", "iPhone", None), None);
    }

    #[test]
    fn guided_brands() {
        assert_eq!(brand("com.garmin.connect.mobile", "Connect", None).and_then(|b| b.guide), Some("garmin"));
        assert_eq!(name("com.whoop.iphone", "WHOOP", None), Some("Whoop"));
        assert_eq!(name("com.ouraring.oura", "Oura", None), Some("Oura"));
        assert_eq!(name("com.yf.coros", "COROS", None), Some("Coros"));
        assert_eq!(name("com.fitbit.FitbitMobile", "Google Health", None), Some("Fitbit"));
        assert_eq!(name("com.xiaomi.wearable", "Mi Fitness", None), Some("Xiaomi"));
        assert_eq!(name("com.huami.midong", "Zepp Life", None), Some("Xiaomi"));
        assert_eq!(name("com.huawei.iossporthealth", "Huawei Health", None), Some("Huawei"));
    }

    #[test]
    fn other_wearables_and_apps() {
        assert_eq!(name("com.huami.watch", "Zepp", None), Some("Amazfit"));
        assert_eq!(name("fi.polar.polarflow", "Polar Flow", None), Some("Polar"));
        assert_eq!(name("com.withings.wiScaleNG", "Withings", None), Some("Withings"));
        assert_eq!(name("com.strava.stravaride", "Strava", None), None);
        assert_eq!(name("com.northcube.sleepcycle", "Sleep Cycle", None), None);
        // "oura" inside another word is not Oura.
        assert_eq!(name("com.example.tourapp", "Tourapp", None), None);
    }
}
