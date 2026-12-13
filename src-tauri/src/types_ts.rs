//! TypeScript declarations of what the app sends to the UI (src/types.ts), made from the Rust types.
//! `npm run types` writes the file (then formats it); CI checks it is up to date (`npm run types:check`).
use std::path::PathBuf;
use ts_rs::{Config, TS};

use crate::character::{
    Character, EquipSlot, Gear, Load, RuneEnhance, RuneEnhanceStep, UpgradeMaterial,
};
use crate::chat::{ChatGuild, ChatGuilds, ChatHeard, ChatLine, ChatPage, ChatQuery, ChatRegion};
use crate::config::Forced;
use crate::dev::{DevRecording, DevReplayInfo};
use crate::engine::{State, Status, Warn, WarnKind};
use crate::ext::ExtEvent;
use crate::game::{
    AbyssDifficulty, AbyssGroupInfo, AbyssSchedule, AbyssStageInfo, AlteringItem, ArbeitInfo,
    ArbeitKind, BarterCycle, BarterProduct, BarterScope, BarterShop, DimensionHoleLimits,
    GameNames, GearEffect, GearEffectKind, ItemLabel, MissionEntry, PartTimeLevel, PlaceBook,
    PlaceSpot, RaidGroupInfo, RaidInfo, RaidRotation, Rarity, Recipe, RecipeIngredient, Socketable,
    Standing,
};
use crate::map::{MapView, Mate, Prop, PropKind, Spot};
use crate::notify::{
    Channel, DevicePrefs, NoticeKind, Notification, NotifyConfig, NotifyList, NotifyRule,
    QuietHours,
};
use crate::overlay::{
    AlteringConfig, Fps, MeterConfig, MinimapConfig, OverlayConfig, OverlayFrame, RankRow, Ranking,
    StageView,
};
use crate::profile::ProfileInfo;
use crate::progress::{
    AbyssSeasonState, AbyssStageState, AlterStation, AlterStationState, AlterStationWork,
    AlteringQueueState, ArbeitBoardState, ArbeitJobState, ArbeitStatus, BarterPurchaseState,
    CharacterProgress, DimensionState, HeldEquipmentState, InventoryState, ItemPlace,
    ItemStockState, MembershipState, MissionProgress, MoneyStockState, Progress, QuestKind,
    QuestObjectiveState, QuestState, QuestStatus, RaidGroupState, RaidState, Records,
    SocketableStockState,
};
use crate::push::{PushStatus, SubKeys, Subscription};
use crate::replay::ReplayFrame;
use crate::rules::{
    ArbeitBoard, ArbeitRow, CharacterNow, MissionKind, MissionList, MissionRow, ObjectiveRow,
    Piece, ProductLeft, ProgressNow, QuestFilter, QuestPhase, QuestRow, ShopStock,
};
use crate::sysstat::Usage;
use crate::update::UpdaterState;
use crate::web::{Access, AccessUrl, Update};
use crate::{
    BarterTrack, BuildInfo, CloseAction, Config as AppConfig, CoreBuild, DeviceInfo, Language,
    LimitBy, Prefs, RegionInfo,
};
use mmk_ext::host::{
    HookInfo, Info as ExtensionInfo, Order as HookOrder, Page as ExtensionPage, Ui as ExtensionUi,
};
use mmk_meter::calc::{CalcGap, CalcNote, CalcSource, CalcStep, HitCalc, StepKind};
use mmk_meter::hits::{EffectSpan, HitLog, HitView};
use mmk_meter::view::{
    ActorSeries, ActorView, FightSummary, MeterView, Role, SkillSeries, SkillView, TimelineDetail,
};

const HEADER: &str = "// Shapes of what the backend sends, generated from the Rust types (src-tauri/src/types_ts.rs).\n// Do not edit: change the Rust types and run `npm run types`.\n";

fn generate() -> String {
    // 64-bit ids and sums arrive as JSON numbers, which JSON.parse makes JS numbers (not bigint).
    let cfg = Config::new().with_large_int("number");
    let mut out = String::from(HEADER);
    macro_rules! decl {
        ($($t:ty),* $(,)?) => {$(
            out.push('\n');
            if let Some(docs) = <$t as TS>::docs() {
                out.push_str(&docs);
            }
            out.push_str("export ");
            out.push_str(&<$t as TS>::decl(&cfg));
            out.push('\n');
        )*};
    }
    decl!(
        crate::msg::Msg,
        SkillView,
        Role,
        ActorView,
        MeterView,
        Update,
        SkillSeries,
        ActorSeries,
        TimelineDetail,
        FightSummary,
        HitView,
        HitCalc,
        CalcGap,
        CalcNote,
        CalcStep,
        StepKind,
        CalcSource,
        EffectSpan,
        HitLog,
        Usage,
        State,
        Status,
        Warn,
        WarnKind,
        AppConfig,
        RegionInfo,
        ProfileInfo,
        Prefs,
        BarterTrack,
        LimitBy,
        CloseAction,
        Language,
        NotifyConfig,
        OverlayFrame,
        Fps,
        OverlayConfig,
        MinimapConfig,
        AlteringConfig,
        MeterConfig,
        Ranking,
        RankRow,
        StageView,
        MapView,
        Mate,
        Prop,
        PropKind,
        Spot,
        NotifyRule,
        Channel,
        QuietHours,
        NoticeKind,
        Notification,
        NotifyList,
        DevicePrefs,
        Subscription,
        SubKeys,
        PushStatus,
        Access,
        AccessUrl,
        DeviceInfo,
        GameNames,
        MissionEntry,
        RaidGroupInfo,
        RaidInfo,
        AbyssGroupInfo,
        AbyssDifficulty,
        AbyssStageInfo,
        AbyssSchedule,
        RaidRotation,
        DimensionHoleLimits,
        ArbeitInfo,
        ArbeitKind,
        PartTimeLevel,
        PlaceSpot,
        PlaceBook,
        Standing,
        BarterShop,
        BarterCycle,
        BarterScope,
        BarterProduct,
        AlteringItem,
        ItemLabel,
        Recipe,
        RecipeIngredient,
        Rarity,
        Progress,
        CharacterProgress,
        MissionProgress,
        Records,
        AbyssSeasonState,
        AbyssStageState,
        RaidGroupState,
        RaidState,
        DimensionState,
        MembershipState,
        ArbeitBoardState,
        ArbeitJobState,
        ArbeitStatus,
        BarterPurchaseState,
        AlterStationState,
        AlteringQueueState,
        AlterStationWork,
        AlterStation,
        InventoryState,
        ItemStockState,
        SocketableStockState,
        HeldEquipmentState,
        ItemPlace,
        GearEffect,
        GearEffectKind,
        Socketable,
        MoneyStockState,
        QuestState,
        QuestObjectiveState,
        QuestKind,
        QuestStatus,
        ProgressNow,
        CharacterNow,
        MissionKind,
        MissionList,
        MissionRow,
        ShopStock,
        ProductLeft,
        QuestRow,
        ObjectiveRow,
        QuestPhase,
        QuestFilter,
        ArbeitBoard,
        ArbeitRow,
        Piece,
        ChatLine,
        ChatQuery,
        ChatPage,
        ChatGuild,
        ChatGuilds,
        ChatRegion,
        ChatHeard,
        EquipSlot,
        Load,
        Gear,
        RuneEnhance,
        RuneEnhanceStep,
        UpgradeMaterial,
        Character,
        UpdaterState,
        BuildInfo,
        CoreBuild,
        ReplayFrame,
        ExtensionInfo,
        ExtensionUi,
        ExtensionPage,
        HookInfo,
        HookOrder,
        ExtEvent,
        DevReplayInfo,
        DevRecording,
        Forced,
    );
    // Every command, by the name the UI calls it with (commands.rs).
    let names: Vec<String> = crate::COMMANDS
        .iter()
        .map(|c| format!("  | '{}'", c.name))
        .collect();
    out.push_str(&format!("\n/** The app's commands (the list is in src-tauri/src/lib.rs). */\nexport type Command =\n{}\n", names.join("\n")));
    // Values the UI has to agree with the backend on.
    let mut value = |docs: &str, name: &str, ty: &str, v: String| {
        out.push_str(&format!("\n/** {docs} */\nexport const {name}{ty} = {v}\n"))
    };
    value(
        "`skill` of extra damage that belongs to no skill or status effect.",
        "EXTRA_SKILL",
        "",
        mmk_meter::EXTRA_SKILL.to_string(),
    );
    value(
        "Set in `skill` when the damage is a status effect's: the other bits are the effect's key.",
        "EFFECT_SKILL",
        "",
        mmk_meter::EFFECT_SKILL.to_string(),
    );
    value(
        "Seconds of each timeline a partial meter update carries (web.rs).",
        "TAIL_SECS",
        "",
        crate::web::TAIL_SECS.to_string(),
    );
    value(
        "Every this many meter updates, the whole view goes (web.rs).",
        "FULL_EVERY",
        "",
        crate::web::FULL_EVERY.to_string(),
    );
    value(
        "The settings of a first start (`saveCaptures`, `replayEnabled`, `deadlockDetection`, `webviewDebugging` and `logToStderr` start off).",
        "DEFAULT_CONFIG",
        ": Config",
        serde_json::to_string_pretty(&AppConfig::default()).unwrap(),
    );
    value(
        "The settings whose change starts capture again when saved (`config::Setting::restarts_capture`).",
        "RESTARTS_CAPTURE",
        ": readonly (keyof Config)[]",
        serde_json::to_string(
            &crate::config::SETTINGS
                .iter()
                .filter(|s| s.restarts_capture)
                .map(|s| s.key)
                .collect::<Vec<_>>(),
        )
        .unwrap(),
    );
    value(
        "Display preferences until the app has some (`units` aside: until chosen, the UI follows the language's).",
        "DEFAULT_PREFS",
        ": Prefs",
        serde_json::to_string_pretty(&Prefs::default()).unwrap(),
    );
    value(
        "The barter page's choices until the account in use has some.",
        "DEFAULT_BARTER",
        ": BarterTrack",
        serde_json::to_string_pretty(&BarterTrack::default()).unwrap(),
    );
    out
}

/// Run by `npm run types`.
#[test]
#[ignore]
fn write_types_ts() {
    std::fs::write(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/types.ts"),
        generate(),
    )
    .unwrap();
}
