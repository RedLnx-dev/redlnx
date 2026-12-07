// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

use super::*;
use rusqlite::Connection;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_catalog_path(test_name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!("redlnx-lrcat-{}-{}.sqlite", test_name, nanos))
}
#[test]
fn legacy_correction_tables_and_brushes_reach_the_masks() {
    let blob = r#"s = { CircularGradientBasedCorrections = { { CorrectionActive = true,
CorrectionAmount = 1,
CorrectionMasks = { { Bottom = 0.9, Feather = 50, Flipped = false, Left = 0.4, Right = 0.6, Top = 0.1, What = "Mask/CircularGradient" } },
LocalExposure2012 = 0.2,
What = "Correction" } },
Exposure2012 = 0.1,
GradientBasedCorrections = { { CorrectionActive = true,
CorrectionAmount = 1,
CorrectionMasks = { { FullX = 0.6, FullY = 0.8, What = "Mask/Gradient", ZeroX = 0.6, ZeroY = 0.4 } },
LocalExposure2012 = -0.3,
What = "Correction" } },
MaskGroupBasedCorrections = { { CorrectionActive = true,
CorrectionAmount = 1,
CorrectionMasks = { { MaskActive = true, MaskBlendMode = 0, MaskID = "agg", MaskValue = 1,
Masks = { { CenterWeight = 0.5, Dabs = { "d 0.1 0.2", "d 0.15 0.25" }, Flow = 1, MaskValue = 1, Radius = 0.05, What = "Mask/Paint" } },
What = "Mask/Aggregate" } },
LocalContrast2012 = 0.4,
What = "Correction" } },
PaintBasedCorrections = { { CorrectionActive = true,
CorrectionAmount = 0.5,
CorrectionID = "legacy-brush",
CorrectionMasks = { { CenterWeight = 0, Dabs = { "d 0.3 0.4" }, Flow = 1, MaskValue = 1, Radius = 0.1, What = "Mask/Paint" },
{ Dabs = { "d 0.31 0.41" }, MaskValue = 0, Radius = 0.02, What = "Mask/Paint" } },
LocalExposure2012 = 0.6,
What = "Correction" } } }"#;

    let masks = parse_adjustments(blob).expect("legacy blob parses").masks;
    let linear = masks.iter().find_map(|mask| match mask {
        Mask::Linear(linear) => Some(linear),
        _ => None,
    });
    let linear = linear.expect("linear gradient from GradientBasedCorrections");
    assert!((linear.adjustments.exposure + 0.3).abs() < 1e-4);
    assert!(masks.iter().any(|mask| matches!(mask, Mask::Radial(_))));

    let brushes: Vec<_> = masks
        .iter()
        .filter_map(|mask| match mask {
            Mask::Brush(brush) => Some(brush),
            _ => None,
        })
        .collect();
    assert_eq!(brushes.len(), 2);
    let aggregate = brushes.iter().find(|brush| brush.id == "agg").unwrap();
    assert_eq!(aggregate.strokes[0].points.len(), 2);
    assert!((aggregate.strokes[0].size - 0.05).abs() < 1e-6);
    let legacy = brushes
        .iter()
        .find(|brush| brush.id == "legacy-brush")
        .unwrap();
    assert_eq!(
        legacy
            .strokes
            .iter()
            .map(|stroke| stroke.eraser)
            .collect::<Vec<_>>(),
        [false, true]
    );
    assert!((legacy.adjustments.exposure - 0.3).abs() < 1e-4);
}

#[test]
fn load_develop_records_preserves_capture_time_precision() {
    let catalog_path = temp_catalog_path("capture-date");
    {
        let conn = Connection::open(&catalog_path).expect("create test catalog");
        conn.execute_batch(
            "
            CREATE TABLE Adobe_ImageDevelopSettings (
                id_local INTEGER PRIMARY KEY,
                image INTEGER NOT NULL,
                text TEXT NOT NULL
            );
            CREATE TABLE Adobe_images (
                id_local INTEGER PRIMARY KEY,
                captureTime TEXT
            );
            ",
        )
        .expect("create schema");

        conn.execute(
            "INSERT INTO Adobe_ImageDevelopSettings (id_local, image, text) VALUES (?1, ?2, ?3)",
            rusqlite::params![1i64, 12i64, r#"crs:Exposure2012=\"0.30\""#],
        )
        .expect("insert settings");
        conn.execute(
            "INSERT INTO Adobe_images (id_local, captureTime) VALUES (?1, ?2)",
            rusqlite::params![12i64, "2024-05-18T14:22:00"],
        )
        .expect("insert image row");
        conn.execute(
            "INSERT INTO Adobe_ImageDevelopSettings (id_local, image, text) VALUES (?1, ?2, ?3)",
            rusqlite::params![2i64, 13i64, r#"crs:Exposure2012=\"0.10\""#],
        )
        .expect("insert second settings");
        conn.execute(
            "INSERT INTO Adobe_images (id_local, captureTime) VALUES (?1, ?2)",
            rusqlite::params![13i64, "2024-05-18T18:47:12.125"],
        )
        .expect("insert second image row");
    }

    let loaded = load_develop_records(&catalog_path, &[]).expect("catalog should load");
    let first = loaded.records.first().expect("expected first record");
    let second = loaded.records.get(1).expect("expected second record");

    assert_eq!(first.capture_date.as_deref(), Some("2024-05-18T14:22:00Z"));
    assert_eq!(
        second.capture_date.as_deref(),
        Some("2024-05-18T18:47:12.125Z")
    );
    assert_ne!(first.capture_date, second.capture_date);

    let _ = std::fs::remove_file(&catalog_path);
}

#[test]
fn load_keyword_tree_reads_hierarchy_and_memberships() {
    let path = temp_catalog_path("keyword-tree");
    let conn = Connection::open(&path).expect("create temp catalog");
    conn.execute_batch(
        r#"
        CREATE TABLE AgLibraryKeyword (
            id_local INTEGER PRIMARY KEY,
            parent INTEGER,
            name TEXT
        );
        CREATE TABLE AgLibraryKeywordImage (
            id_local INTEGER PRIMARY KEY,
            image INTEGER NOT NULL,
            tag INTEGER NOT NULL
        );

        -- id 1 is the unnamed lrcat root: dropped, its children become roots.
        INSERT INTO AgLibraryKeyword (id_local, parent, name) VALUES
            (1, NULL, NULL),
            (2, 1, 'travel'),
            (3, 2, 'italy'),
            (4, 3, 'rome');
        INSERT INTO AgLibraryKeywordImage (id_local, image, tag) VALUES
            (1, 100, 3),
            (2, 100, 4),
            (3, 101, 2),
            (4, 102, 1);
        "#,
    )
    .expect("seed temp catalog");
    drop(conn);

    let tree = load_keyword_tree(&path).expect("load keyword tree");
    assert_eq!(tree.keywords.len(), 3, "unnamed root dropped");
    assert!(tree.keywords.contains(&(2, None, "travel".to_string())));
    assert!(tree.keywords.contains(&(3, Some(2), "italy".to_string())));
    assert!(tree.keywords.contains(&(4, Some(3), "rome".to_string())));
    assert_eq!(
        tree.memberships,
        vec![(100, 3), (100, 4), (101, 2)],
        "membership on the dropped root keyword is filtered out"
    );

    let _ = std::fs::remove_file(path);
}

#[test]
fn image_index_covers_full_library_and_matches_develop_record_ratings() {
    let path = temp_catalog_path("image-index");
    let conn = Connection::open(&path).expect("create temp catalog");
    conn.execute_batch(
        r#"
        CREATE TABLE AgLibraryRootFolder (
            id_local INTEGER PRIMARY KEY,
            absolutePath TEXT NOT NULL,
            name TEXT NOT NULL
        );
        CREATE TABLE AgLibraryFolder (
            id_local INTEGER PRIMARY KEY,
            parentId INTEGER,
            pathFromRoot TEXT NOT NULL,
            rootFolder INTEGER NOT NULL
        );
        CREATE TABLE AgLibraryFile (
            id_local INTEGER PRIMARY KEY,
            baseName TEXT NOT NULL,
            extension TEXT NOT NULL,
            folder INTEGER NOT NULL
        );
        CREATE TABLE Adobe_images (
            id_local INTEGER PRIMARY KEY,
            rootFile INTEGER NOT NULL,
            rating REAL,
            colorLabels TEXT,
            pick REAL,
            fileFormat TEXT,
            orientation TEXT,
            fileWidth REAL,
            fileHeight REAL,
            masterImage INTEGER,
            copyName TEXT
        );
        CREATE TABLE Adobe_ImageDevelopSettings (
            id_local INTEGER PRIMARY KEY,
            image INTEGER,
            text TEXT
        );
        CREATE TABLE AgHarvestedExifMetadata (
            image INTEGER PRIMARY KEY,
            cameraMake TEXT,
            isoSpeedRating REAL,
            hasGPS INTEGER,
            gpsLatitude REAL,
            gpsLongitude REAL
        );

        INSERT INTO AgLibraryRootFolder (id_local, absolutePath, name) VALUES
            (1, '/photos', 'photos');
        INSERT INTO AgLibraryFolder (id_local, parentId, pathFromRoot, rootFolder) VALUES
            (10, NULL, '2024', 1);
        INSERT INTO AgLibraryFile (id_local, baseName, extension, folder) VALUES
            (1000, 'developed', 'RAF', 10),
            (1001, 'untouched', 'RAF', 10);
        -- image 100 developed; image 101 NEVER developed (no settings row);
        -- image 102 is a VC of 100 (masterImage sentinel 0 = not-a-VC on 100/101).
        INSERT INTO Adobe_images
            (id_local, rootFile, rating, colorLabels, pick, fileFormat, orientation, fileWidth, fileHeight, masterImage, copyName)
        VALUES
            (100, 1000, 5.0, 'Red', 1.0, 'RAW', 'AB', 7728.0, 5152.0, 0, NULL),
            (101, 1001, 3.0, 'Green', -1.0, 'RAW', 'AB', NULL, 0.0, NULL, NULL),
            (102, 1000, NULL, NULL, 0.0, 'RAW', 'AB', 7728.0, 5152.0, 100, 'Copy 1');
        INSERT INTO Adobe_ImageDevelopSettings (id_local, image, text) VALUES
            (1, 100, 's = { Exposure2012 = 0.5 }'),
            (2, 102, 's = { Exposure2012 = -0.25 }');
        INSERT INTO AgHarvestedExifMetadata (image, cameraMake, isoSpeedRating, hasGPS, gpsLatitude, gpsLongitude) VALUES
            (100, 'FUJIFILM', 800.0, 1, 41.9, 12.5),
            (101, 'FUJIFILM', 1600.0, 1, 45.4, 9.2);
        "#,
    )
    .expect("seed temp catalog");
    drop(conn);

    let index = load_image_index(&path).expect("load image index");
    assert_eq!(index.len(), 3, "full library: developed + untouched + VC");

    let developed = index.iter().find(|r| r.image_id == 100).expect("100");
    assert_eq!(developed.file_width, Some(7728));
    assert_eq!(developed.file_height, Some(5152));

    let untouched = index.iter().find(|r| r.image_id == 101).expect("101");
    assert_eq!(untouched.master_image, None);
    assert_eq!(untouched.rating, Some(3));
    assert_eq!(untouched.file_width, None);
    assert_eq!(
        untouched.file_height, None,
        "zero height reads back as None"
    );
    assert_eq!(untouched.color_label.as_deref(), Some("Green"));
    assert_eq!(untouched.pick_status, Some(-1));
    assert_eq!(
        untouched.raw_path.as_deref(),
        Some("/photos/2024/untouched.RAF")
    );
    assert_eq!(untouched.camera_make.as_deref(), Some("FUJIFILM"));
    assert_eq!(untouched.iso, Some(1600));
    assert!((untouched.gps_latitude.expect("lat") - 45.4).abs() < 1e-9);

    let vc = index.iter().find(|r| r.image_id == 102).expect("102");
    assert_eq!(
        vc.master_image,
        Some(100),
        "sentinel 0 filtered, real master kept"
    );
    assert_eq!(vc.copy_name.as_deref(), Some("Copy 1"));

    // Parity: for developed images the image-index fields must match what the
    // develop-record path reads (same image-table source).
    let loaded = load_develop_records(&path, &[]).expect("develop records");
    assert_eq!(loaded.records.len(), 2, "develop path stays develop-scoped");
    for record in &loaded.records {
        let image = index
            .iter()
            .find(|r| r.image_id == record.image_id)
            .expect("developed image in index");
        assert_eq!(
            image.rating, record.rating,
            "rating parity {}",
            record.image_id
        );
        assert_eq!(image.color_label, record.color_label, "label parity");
        assert_eq!(image.pick_status, record.pick_status, "pick parity");
        assert_eq!(image.raw_path, record.raw_path, "path parity");
        assert_eq!(image.master_image, record.master_image, "vc parity");
        assert_eq!(image.gps_latitude, record.gps_latitude, "gps parity");
    }

    let _ = std::fs::remove_file(path);
}
