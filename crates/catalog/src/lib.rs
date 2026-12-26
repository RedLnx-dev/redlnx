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

//! RedLnx catalog store spine: embedded PostgreSQL + pgvector.
//!
//! Small modules, on purpose:
//! - [`lifecycle`] — brings up the server shipped with the app, migrates.
//! - [`store`] — minimal typed insert/query over the frozen schema.
//! - [`import`] — one-shot lrcat → empty store import.
//! - `error` — the crate error type.
//!
//! The schema (identity `asset`/`file`/`variant`, canonical-on-file,
//! derived-costly, ingest) is versioned in `migrations/` and frozen.

pub mod asset_lineage;
pub mod auto_crop;
pub mod availability;
pub mod backup;
pub mod batch_journal;
pub mod capture_time_backfill;
pub mod capture_time_correction;
pub mod catalog_root;
pub mod collateral_path;
pub mod collaterals;
pub mod collection_file;
pub mod collection_style;
pub mod collection_tombstone;
pub mod collections;
pub mod cull_bursts;
pub mod cull_choice;
pub mod dedup;
pub mod denoise_plane;
pub mod details;
pub mod error;
pub mod export_run;
pub mod face_grouping;
pub mod face_people;
pub mod face_queue;
pub mod faces;
pub mod fileops_apply;
pub mod fileops_cross_volume;
pub mod fileops_folder;
pub mod fileops_journal;
pub mod fileops_plan;
pub mod fileops_repoint;
pub mod fileops_trash;
pub mod fingerprint;
pub mod folder_work;
pub mod geotag;
pub mod history;
pub mod history_file;
pub mod hot_folder;
pub mod import;
pub mod ingest;
pub mod ingress;
pub mod ingress_walk;
pub mod iptc;
pub mod job_policy;
pub(crate) mod keywords;
pub mod lifecycle;
pub mod maintenance;
pub mod map;
pub mod mask_selection_file;
pub mod media_watcher;
pub mod missing_check;
pub mod mood_facts;
pub mod neardup;
pub mod path_text;
pub mod photo_variant_file;
pub mod photo_variants;
pub mod previews;
pub mod query;
pub mod raw_pairs;
pub mod relink;
pub mod retry;
pub mod semantic;
mod sidecar_file;
pub mod smart_collections;
pub mod store;
pub mod styles;
pub mod train_sources;
pub mod twins;
pub mod workspaces;

pub use auto_crop::{AUTO_CROP_STAGE, PersistedAutoCrop};
pub use availability::{CatalogFilePath, CatalogFileTarget, CatalogRelocation};
pub use backup::{
    BACKUP_EXT, BUNDLE_SCHEMA_VERSION, BackupCarrier, BackupEstimate, BackupManifest, BackupReport,
    BackupSources, RestoreMode, RestoreReport, TABLE_INVENTORY, TableCount, TableInventory,
    create_backup, estimate_backup, inspect_backup, read_backup_manifest, restore_backup,
};
pub use batch_journal::{BatchJournalRow, BatchSummary, JournalStatus};
pub use capture_time_backfill::{CaptureTimeBackfillCandidate, CaptureTimeUpdate};
pub use capture_time_correction::{CaptureTimeCorrection, CaptureTimeTarget, shifted_time};
pub use catalog_root::RootMove;
pub use collateral_path::{
    COLLATERAL_FILE_EXT, CollateralPlacement, collateral_dir, collateral_dir_of, photo_folder,
    photo_sidecar_path,
};
pub use collaterals::{Collateral, CollateralKind, collaterals_of};
pub use collection_file::{
    COLLECTION_FILE_EXT, COLLECTION_SCHEMA_VERSION, CollectionFile, CollectionKind,
    CollectionMember, CollectionStyle, RebuildReport, delete_collection_file,
    merge_collection_files, read_collection_file, scan_collection_dir, write_collection_file,
};
pub use cull_bursts::{CullCandidate, CullScope};
pub use dedup::{
    AbsorbReport, DuplicateCopy, DuplicateGroup, DuplicateReport, RemovedFile, fingerprint_hex,
};
pub use details::AssetDetails;
pub use error::{CatalogError, Result};
pub use export_run::{ExportRun, ExportRunItem, ExportRunState};
pub use face_grouping::{GroupingFace, PersonPrototypes, SeedFloors};
pub use face_people::{FaceCropSource, FacePerson, FaceRef, PeopleScope, PersonSummary, PhotoFace};
pub use face_queue::{
    FacesScope, FacesWork, faces_detect_stage, faces_embed_stage, faces_group_stage,
};
pub use faces::{
    AssignmentSource, ConstraintKind, FaceAssignment, FaceDetection, FaceScan, FaceVector,
    MergeRecord, NewFaceDetection, Person, PersonConstraint,
};
pub use fileops_apply::{
    ApplyRefusal, MoveOutcome, adopt_later_collaterals, discard_undone_sources, mark_phase,
    mark_undo_catalog_done, move_planned_files, move_planned_pairs, resume_move, undo_moved_files,
};
pub use fileops_cross_volume::{
    CarryOps, DiscardOutcome, SendToTrash, VerifiedCopy, crossing_bytes, discard_carried_sources,
    room_for,
};
pub use fileops_folder::{
    FolderTreeTotals, discard_crossed_folder_source, discard_undone_folder_source,
    folder_collateral_move, folder_move_totals, folder_tree_totals, move_folder,
    move_folder_cross_volume, resume_folder_move, undo_crossed_folder_move, undo_folder_move,
};
pub use fileops_journal::{
    FileOp, FileOpJournal, FileOpPhase, FolderRecord, MovedDir, MovedFile, OpCapability,
    OperationSummary, PhotoRecord, SourceDisposal, TransferMode, journal_path, operations_count,
    read_journal, recent_operations, summarize_journal, undo_interrupted, write_journal,
};
pub use fileops_plan::{
    DestinationChoice, DestinationVolume, FileOpsPlan, MovePlanRequest, PhotoPlan, PlanConstraint,
    PlanInput, PlanRefusal, PlanTotals, RefusalReason, RenamePlanRequest, plan_move, plan_rename,
    plan_renames, renamed_xmp,
};
pub use fileops_repoint::{MoveRepoint, PathChange, RepointCounts};
pub use fileops_trash::{
    DeleteMode, DeleteOutcome, DeletePhoto, DeletePlan, DeleteStop, DeleteTotals,
    TRASH_EXPIRY_WARNING_DAYS, TRASH_TTL_DAYS, TrashOwnership, TrashedItem, delete_planned,
    erased_assets, ours, ours_older_than, plan_delete, restore_journal, trash_roots,
};
pub use fingerprint::{
    FINGERPRINT_STAGE, FileRecord, FingerprintOptions, FingerprintPassProgress,
    FingerprintPassSummary, FingerprintProgress, FingerprintWork,
};
pub use history::{HistoryProjectionReport, NativeHistoryAppend};
pub use history_file::{
    HISTORY_SCHEMA_VERSION, HistoryAppendReport, HistoryAssetRef, HistorySource, HistoryStep,
    HistoryStepInput, HistoryVariantRef, append_history_steps, previous_history_step,
    read_history_file,
};
pub use hot_folder::HotFolder;
pub use import::{
    DevelopResetReport, DevelopResetRestoreReport, ImportCounters, ImportReport, ImportStage,
    ImportedDevelop, IncomingDevelop, KeptExifConflict, LrcatCollectionNode, LrcatFolderNode,
    LrcatHistoryImportReport, LrcatHistoryPreflight, LrcatImportManifest, LrcatImportOptions,
    LrcatImportScope, LrcatMetadataState, LrcatSyncApplyReport, LrcatSyncConflict, LrcatSyncCounts,
    LrcatSyncPlanSummary, LrcatSyncRunSummary, LrcatSyncSelection, LrcatSyncUndoReport,
    SidecarChange, SourceAdoptionReport, SyncCategory, XmpStamp, adopt_lrcat_source, import_lrcat,
    import_lrcat_with_progress, inspect_lrcat, inspect_lrcat_history, lrcat_image_develop,
    same_develop,
};
pub use ingest::{
    EmbeddingProgress, EmbeddingWork, FailureReasonCount, embedding_stage, hnsw_index_name,
};
pub use ingress::{
    IngressReport, PhotoMeta, discover_photo_paths, file_stat, is_ingress_photo, register_paths,
    stat_drifted,
};
pub use ingress_walk::{
    PhotoWalk, WalkOptions, walk_all, walk_photo_files, walk_photo_paths, walk_volume,
};
pub use iptc::{IPTC_BACKFILL_STAGE, IptcBackfillProgress, IptcBackfillSource, StoredIptc};
pub use job_policy::{JobPolicy, JobSchedule};
pub use lifecycle::{Catalog, connect_pool};
pub use mask_selection_file::referenced_rasters;
pub use media_watcher::{
    MediaInserted, MediaWatcher, MediaWatcherError, forward_media_events, system_media_watcher,
};
pub use missing_check::{FolderChecked, MissingFile};
pub use mood_facts::{MoodDevelop, MoodPhoto};
pub use neardup::{
    NEARDUP_BURST_GAP_SECS, NEARDUP_KNN, NEARDUP_MAX_DISTANCE, NEARDUP_MIN_COSINE, NearDupGroup,
    NearDupOptions, NearDupPassProgress, NearDupPassSummary, NearDupProgress, NearDupReport,
    neardup_stage,
};
pub use path_text::{canonical_path_of, canonical_path_text};
pub use photo_variant_file::{
    PHOTO_VARIANT_SCHEMA_VERSION, PhotoVariantAppendReport, PhotoVariantChange, PhotoVariantEvent,
    PhotoVariantOrigin, PhotoVariantRecord, append_photo_variant_events, read_photo_variant_events,
    read_photo_variants, resolve_photo_variant_events,
};
pub use previews::{PREVIEWS_STAGE, PreviewWork};
pub use query::{
    DEFAULT_QUERY_LIMIT, FacetVocab, QueryIr, SortDir, SortKey, SortSpec, parse_query,
};
pub use raw_pairs::{RawPair, bind_move_pairs, keep_partner_xmp, pair_role};
pub use relink::RelinkSweepReport;
pub use retry::{FailureClass, RetryCounters, TRANSIENT_RETRY_CAP, classify_failure};
pub use semantic::{CULL_EVIDENCE_SCHEMA, PersistedSemantic, SEMANTIC_STAGE, SemanticWork};
pub use sidecar_file::{SIDECAR_SCHEMA_VERSION, merge_sidecar};
pub use smart_collections::SmartCollection;
pub use sqlx::PgPool;
pub use store::{
    AssetCard, AssetCursor, BucketGranularity, BucketPage, CollectionCard, CollectionNode,
    FacetFilter, FolderCount, KeywordCount, MonthBucket, QUERY_LIMIT_CAP, RelativeSpan, SpanUnit,
    Store, UNKNOWN_BUCKET,
};
pub use train_sources::{
    JobScope, NATIVE_DEVELOP_SCHEMA, NATIVE_DEVELOP_SOURCE, NativeDevelopEnvelope, ScopePhoto,
    TRAIN_SOURCE_COLLECTION, TRAIN_SOURCE_FOLDER, TrainFlagRow, TrainSourceDevelop, TrainSourceRow,
};
pub use twins::{Carries, Twin, TwinCandidate, resolve_twins};
pub use workspaces::{
    AutoImportFolder, WORKSPACE_FILE_EXT, Workspace, WorkspaceExport, WorkspaceImport,
    WorkspaceRebuildReport, WorkspaceSettings,
};

pub use styles::{
    StyleManifest, StyleRescanResult, StyleRow, hash_style_layers, is_valid_style_kind,
    rescan_styles_index, scan_styles_dirs,
};
