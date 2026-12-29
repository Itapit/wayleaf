//! Workflow test: reverse-geocoding GPS coords → city names.
//!
//! Hermetic: builds a tiny throwaway GeoNames SQLite in a tempdir
//! with five cities (Visakhapatnam PPLA2 + Rasapudipalem PPL +
//! Gajuwaka PPL + Paris PPLC + Tokyo PPLA), then exercises the
//! geocoder against it. No dependency on the production
//! `data/geonames.db` — every test is self-contained and runs in
//! milliseconds.
//!
//! Pins two service behaviours:
//!   - admin-seat feature codes (PPLA/PPLA2/PPLC) beat plain PPL
//!     even when PPL is nearer or has higher population. This was
//!     the recent Visakhapatnam-vs-Rasapudipalem regression.
//!   - coordinates with no city within MAX_CITY_DISTANCE_KM (100 km)
//!     return None — we don't tag rural photos with a city 200 km
//!     away.

use rusqlite::Connection;
use tempfile::TempDir;

use smriti::services::geocoding::GeocodingService;
use smriti::services::places::PlacesIndex;

/// Build a tiny throwaway geonames-shaped SQLite at the returned
/// path. Schema matches what `smriti::db::geonames::build_geonames_db`
/// produces (v2 — includes `feature_code`). Returns the tempdir
/// (held alive by the caller) and the path the geocoder reads from.
fn make_test_geonames() -> (TempDir, std::path::PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("smriti-geonames-")
        .tempdir()
        .unwrap();
    let db_path = dir.path().join("geonames.db");
    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch(
        r#"
        CREATE TABLE cities (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            ascii_name TEXT NOT NULL,
            latitude REAL NOT NULL,
            longitude REAL NOT NULL,
            country_code TEXT NOT NULL,
            country_name TEXT NOT NULL,
            population INTEGER,
            feature_code TEXT,
            timezone TEXT
        );
        CREATE TABLE countries (code TEXT PRIMARY KEY, name TEXT NOT NULL);
        INSERT INTO countries VALUES ('IL', 'Israel');
        CREATE INDEX idx_cities_coords ON cities(latitude, longitude);
        CREATE INDEX idx_cities_feature ON cities(feature_code);
        "#,
    )
    .unwrap();

    // (name, ascii_name, lat, lng, country_code, country_name,
    //  population, feature_code)
    type CityRow = (
        &'static str,
        &'static str,
        f64,
        f64,
        &'static str,
        &'static str,
        i64,
        &'static str,
    );
    let rows: &[CityRow] = &[
        // Vizag-area trio — the regression scenario. Rasapudipalem
        // has the highest population (bogus upstream tag) and is
        // closest to some coordinates, but Visakhapatnam is PPLA2
        // (district seat) and must win.
        (
            "Visakhapatnam",
            "Visakhapatnam",
            17.6868,
            83.2185,
            "IN",
            "India",
            1_063_178,
            "PPLA2",
        ),
        (
            "Rasapudipalem",
            "Rasapudipalem",
            17.7330,
            83.3162,
            "IN",
            "India",
            1_728_128,
            "PPL",
        ),
        (
            "Gajuwaka", "Gajuwaka", 17.7000, 83.2166, "IN", "India", 258_944, "PPL",
        ),
        // National capitals, comfortably above the population floor.
        (
            "Paris", "Paris", 48.8566, 2.3522, "FR", "France", 2_148_271, "PPLC",
        ),
        (
            "Tokyo", "Tokyo", 35.6762, 139.6503, "JP", "Japan", 8_336_599, "PPLA",
        ),
        (
            "Dateline City",
            "Dateline City",
            0.1,
            -179.7,
            "FJ",
            "Fiji",
            200_000,
            "PPL",
        ),
        // Around Israel's borders, codes and populations as in GeoNames.
        // Capitals outrank every closer town by kind.
        (
            "Haifa", "Haifa", 32.8184, 34.9885, "IL", "Israel", 267_300, "PPLA",
        ),
        (
            "Jerusalem",
            "Jerusalem",
            31.7690,
            35.2163,
            "IL",
            "Israel",
            801_000,
            "PPLA",
        ),
        (
            "Tiberias", "Tiberias", 32.7922, 35.5312, "IL", "Israel", 39_790, "PPLA2",
        ),
        (
            "Metula", "Metula", 33.2792, 35.5795, "IL", "Israel", 1_466, "PPL",
        ),
        (
            "Amman", "Amman", 31.9552, 35.9450, "JO", "Jordan", 1_275_857, "PPLC",
        ),
        (
            "Irbid", "Irbid", 32.5556, 35.8500, "JO", "Jordan", 307_480, "PPLA",
        ),
        (
            "Damascus", "Damascus", 33.5102, 36.2913, "SY", "Syria", 1_569_394, "PPLC",
        ),
        (
            "Beirut", "Beirut", 33.8933, 35.5016, "LB", "Lebanon", 1_916_100, "PPLC",
        ),
        (
            "Eilat", "Eilat", 29.5581, 34.9482, "IL", "Israel", 45588, "PPL",
        ),
        (
            "Tel Aviv", "Tel Aviv", 32.0809, 34.7806, "IL", "Israel", 432892, "PPLA",
        ),
        (
            "Ramat Gan",
            "Ramat Gan",
            32.0823,
            34.8107,
            "IL",
            "Israel",
            128095,
            "PPL",
        ),
        (
            "Katsrin", "Katsrin", 32.9925, 35.6906, "IL", "Israel", 6700, "PPL",
        ),
        (
            "Majdal Shams",
            "Majdal Shams",
            33.2694,
            35.7703,
            "SY",
            "Syria",
            10000,
            "PPL",
        ),
        ("Fiq", "Fiq", 32.7794, 35.7003, "SY", "Syria", 0, "PPLA2"),
        (
            "Nablus",
            "Nablus",
            32.2211,
            35.2544,
            "PS",
            "Palestinian Territory",
            130326,
            "PPLA2",
        ),
        (
            "Gaza",
            "Gaza",
            31.5016,
            34.4667,
            "PS",
            "Palestinian Territory",
            410000,
            "PPLA",
        ),
        // A country with no city of 100,000.
        (
            "Zurich",
            "Zurich",
            47.3667,
            8.5500,
            "CH",
            "Switzerland",
            341_730,
            "PPLA",
        ),
        (
            "Vaduz",
            "Vaduz",
            47.1415,
            9.5215,
            "LI",
            "Liechtenstein",
            5_197,
            "PPLC",
        ),
    ];

    let mut stmt = conn
        .prepare(
            r#"
            INSERT INTO cities
                (name, ascii_name, latitude, longitude, country_code,
                 country_name, population, feature_code, timezone)
            VALUES
                (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)
            "#,
        )
        .unwrap();
    for (name, ascii, lat, lng, cc, country, pop, fcode) in rows {
        stmt.execute(rusqlite::params![
            name, ascii, lat, lng, cc, country, pop, fcode
        ])
        .unwrap();
    }

    (dir, db_path)
}

#[test]
fn vizag_coords_prefer_visakhapatnam_over_neighbourhoods() {
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();

    // Coords at Visakhapatnam city centre. All three vizag-area
    // cities are within 5 km but only Visakhapatnam is PPLA2 —
    // feature-code ranking must promote it.
    let r = svc
        .reverse_geocode(17.6868, 83.2185)
        .expect("vizag should geocode");
    assert_eq!(
        r.city, "Visakhapatnam",
        "PPLA2 beats PPL even when PPL is closer"
    );
    assert_eq!(r.country, "India");
}

#[test]
fn rasapudipalem_coords_still_pick_visakhapatnam_via_admin_seat() {
    // Coords AT Rasapudipalem (17.733, 83.316). Naively-nearest
    // would pick Rasapudipalem (distance 0). But Visakhapatnam is
    // PPLA2 (priority 2) vs PPL (priority 6); the priority tiebreak
    // wins regardless of distance.
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();
    let r = svc
        .reverse_geocode(17.7330, 83.3162)
        .expect("should geocode");
    assert_eq!(
        r.city, "Visakhapatnam",
        "admin-seat priority takes precedence over distance"
    );
}

#[test]
fn paris_coords_resolve_to_paris() {
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();
    let r = svc
        .reverse_geocode(48.8566, 2.3522)
        .expect("paris should geocode");
    assert_eq!(r.city, "Paris");
    assert_eq!(r.country, "France");
}

#[test]
fn coords_with_no_city_in_range_return_none() {
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();
    // Middle of the Pacific Ocean — far from every city in our
    // synthetic DB.
    assert!(
        svc.reverse_geocode(0.0, -150.0).is_none(),
        "open ocean should not resolve to anything"
    );
}

#[test]
fn dateline_crossing_coords_can_match_nearby_city() {
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();
    let r = svc
        .reverse_geocode(0.1, 179.8)
        .expect("city just across the dateline should geocode");
    assert_eq!(r.city, "Dateline City");
}

#[test]
fn invalid_coords_return_none_without_querying_the_db() {
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();
    assert!(svc.reverse_geocode(95.0, 0.0).is_none(), "lat > 90");
    assert!(svc.reverse_geocode(0.0, -200.0).is_none(), "lng < -180");
    // Explicit guard against EXIF rows that came in as (0, 0)
    // sentinel coords — without it they'd resolve to "Atlantic
    // Ocean".
    assert!(svc.reverse_geocode(0.0, 0.0).is_none(), "(0,0) sentinel");
}

#[test]
fn a_capital_across_the_border_does_not_name_the_photo() {
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();
    for (spot, lat, lon, city, country) in [
        ("Afula", 32.6080, 35.2890, "Tiberias", "Israel"),
        ("Masada", 31.3156, 35.3537, "Jerusalem", "Israel"),
        // Off the coast, outside every border: the nearest town decides.
        ("Haifa bay", 32.8600, 34.9700, "Haifa", "Israel"),
        // And the other side is still the other side.
        ("Umm Qais", 32.6530, 35.6850, "Amman", "Jordan"),
        ("West of Damascus", 33.4500, 36.0000, "Damascus", "Syria"),
        ("Damour", 33.7300, 35.4550, "Beirut", "Lebanon"),
    ] {
        let r = svc.reverse_geocode(lat, lon).expect(spot);
        assert_eq!(
            (r.city.as_str(), r.country.as_str()),
            (city, country),
            "{spot}"
        );
    }
}

#[test]
fn photos_in_israel_are_named_after_the_closest_town() {
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();
    for (spot, lat, lon, city) in [
        ("Tiberias", 32.7940, 35.5320, "Tiberias"),
        ("Eilat", 29.5500, 34.9550, "Eilat"),
        // The borders put Metula just inside Lebanon; its own country wins.
        ("Metula", 33.2792, 35.5795, "Metula"),
        // Nearer Ramat Gan's centre, but inside a much bigger Tel Aviv.
        ("Tel Aviv east", 32.0800, 34.7970, "Tel Aviv"),
        // The Golan, East Jerusalem and the West Bank count as Israel, under
        // the names of the towns there.
        ("Katzrin", 32.9900, 35.6910, "Katsrin"),
        ("Mas'ada", 33.2320, 35.7560, "Majdal Shams"),
        ("Old City", 31.7767, 35.2345, "Jerusalem"),
        ("Nablus", 32.2220, 35.2550, "Nablus"),
        // A destroyed town GeoNames still lists does not name anything.
        ("Near Fiq", 32.7800, 35.7000, "Tiberias"),
    ] {
        let r = svc.reverse_geocode(lat, lon).expect(spot);
        assert_eq!(
            (r.city.as_str(), r.country.as_str()),
            (city, "Israel"),
            "{spot}"
        );
    }
    let gaza = svc.reverse_geocode(31.5017, 34.4667).unwrap();
    assert_eq!(gaza.country, "Palestinian Territory");
}

#[test]
fn installed_villages_name_photos_in_israel() {
    let (dir, db) = make_test_geonames();
    let places = dir.path().join("places.db");
    let row = |id: u32, name: &str, lat: f64, lon: f64, class: &str, code: &str| {
        format!(
            "{id}\t{name}\t{name}\t\t{lat}\t{lon}\t{class}\t{code}\tIL\t\t\t\t\t\t0\t\t\tUTC\t\n"
        )
    };
    let rows = [
        row(1, "Ein Gev", 32.7830, 35.6390, "P", "PPL"),
        row(2, "Rehavia", 31.7740, 35.2130, "P", "PPL"),
        row(3, "Hippos", 32.7790, 35.6590, "S", "RUIN"),
    ]
    .concat();
    let conn = Connection::open(&places).unwrap();
    smriti::services::places::load_country(&conn, "IL", rows.as_bytes()).unwrap();
    drop(conn);

    let svc = GeocodingService::new(&db)
        .unwrap()
        .with_places(PlacesIndex::open(&places));
    let city = |lat, lon| svc.reverse_geocode(lat, lon).unwrap().city;
    assert_eq!(city(32.7800, 35.6420), "Ein Gev");
    // A sight names no photo, only the village by it.
    assert_eq!(city(32.7790, 35.6590), "Ein Gev");
    // Inside a city, the city, not a neighbourhood listed as a village.
    assert_eq!(city(31.7740, 35.2130), "Jerusalem");
}

#[test]
fn a_country_without_a_big_city_uses_its_own_town() {
    let (_dir, db) = make_test_geonames();
    let svc = GeocodingService::new(&db).unwrap();
    let r = svc.reverse_geocode(47.1400, 9.5250).expect("Vaduz");
    assert_eq!(
        (r.city.as_str(), r.country.as_str()),
        ("Vaduz", "Liechtenstein")
    );
}
