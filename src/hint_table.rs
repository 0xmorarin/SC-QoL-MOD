use crate::hints::{CNT, IDM};
// 自動生成: 種類番号, 値, 印 (CNT = 残り回数で判定, IDM = アイテムIDで判定)
pub const ENTRIES: &[(u8, u16, u32)] = &[
    (0, 393, 0), // 01 Flower: flowerSource
    (1, 667, 0), // 02 Mushroom: mushroomSource
    (2, 419, 0), // 03 Wild Fruit&Nut: fruitSource
    (2, 712, 0), // 03 Wild Fruit&Nut: nutSource
    (3, 420, 0), // 04 Waystation Fruit&Nut: fruitVillageSource
    (3, 713, 0), // 04 Waystation Fruit&Nut: nutVillageSource
    (4, 1212, 0), // 05 Vegetable: vegetableSource
    (5, 884, IDM), // 06 Berry Bush: id:source_berryBush
    (6, 1264, 0), // 07 Wood Stump: woodSource
    (7, 12121, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12122, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12123, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12124, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12125, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12126, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12127, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12128, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12129, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12130, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12131, IDM), // 08 Stump(untagged): idp:source_stump
    (7, 12132, IDM), // 08 Stump(untagged): idp:source_stump
    (8, 580, 0), // 09 Knot&Spore Wood: knotWoodSource
    (8, 1085, 0), // 09 Knot&Spore Wood: sporeWoodSource
    (9, 738, 0), // 10 Ore: oreSource
    (10, 601, 0), // 11 Lunar Ore: lunarOreSource
    (11, 1100, 0), // 12 Storm Debris: stormSalvageSource
    (12, 514, 0), // 13 Brambles: greensSource
    (13, 875, 0), // 14 Roots: rootSource
    (14, 655, 0), // 15 Moon Shard: moonShardSource
    (15, 115, 0), // 16 Dirty Relic: claySource
    (16, 187, 0), // 17 Blot: critterSource
    (17, 159, 0), // 18 Co-op Blot: coopCritterSource
    (18, 186, 0), // 19 Blot Hollow: critterHollowSource
    (19, 158, 0), // 20 Co-op Hollow: coopCritterHollowSource
    (20, 379, 0), // 21 Fish(Eddy): fishSource
    (21, 942, 0), // 22 Sky Fish Flock: skyFishFlock
    (22, 944, 0), // 23 Sky Fish School: skyFishSchoolSource
    (22, 11527, IDM), // 23 Sky Fish School: idp:source_skyFishSchool_resident
    (22, 11528, IDM), // 23 Sky Fish School: idp:source_skyFishSchool_resident
    (22, 11529, IDM), // 23 Sky Fish School: idp:source_skyFishSchool_resident
    (23, 400, CNT), // 24 Wild Fluffalo: fluffaloWildSource:cnt
    (24, 399, CNT), // 25 Village Fluffalo: fluffaloVillageSource:cnt
    (25, 741, 0), // 26 Wild Ox: oxWildSource
    (26, 740, 0), // 27 Village Ox: oxVillageSource
    (27, 266, 0), // 28 Old Pot: emptyPotSource
    (28, 1094, 0), // 29 Storm Chest: stormChestSource
    (29, 289, 0), // 30 Explorer Cache: explorerCacheSource
    (29, 12153, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12154, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12155, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12156, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12157, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12158, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12159, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12160, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12161, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12162, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12163, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (29, 12164, IDM), // 30 Explorer Cache: idp:source_explorerCache_onboarding
    (30, 7189, IDM), // 31 Supply Cache: id:source_supplyCache
    (31, 9063, IDM), // 32 Hidden Bell&Pot: id:source_hiddenBell
    (31, 9064, IDM), // 32 Hidden Bell&Pot: id:source_hiddenPot
    (32, 582, 0), // 33 Lantern: lanternSource
    (33, 69, 0), // 34 Bell: bellSource
    (34, 1257, 0), // 35 Wind Chime: windChimeSource
    (35, 95, 0), // 36 Campfire&Bonfire: campFireSource
    (35, 446, IDM), // 36 Campfire&Bonfire: id:source_bonFire_Human
    (35, 447, IDM), // 36 Campfire&Bonfire: id:source_bonFire_Shrineworks
    (36, 673, 0), // 37 Music Speaker: musicBoxBackgroundSource
    (37, 968, 0), // 38 Beacon Energy: sparkShardSource
    (38, 9068, IDM), // 39 Whale Migration: id:source_whaleMigration
    (39, 343, 0), // 40 Gifting Fest: FestivalGifting
    (40, 331, 0), // 41 Feast of Bears: festivalBears
    (41, 911, 0), // 42 Shadow Fest&Neep: shadowFestival
    (41, 683, 0), // 42 Shadow Fest&Neep: neepSource
    (41, 11440, IDM), // 42 Shadow Fest&Neep: id:source_shadow_NeepMother
    (42, 365, 0), // 43 Trikkwalla: FestivalTricks
    (43, 367, 0), // 44 Wildflower Fest: festivalWildflower
    (43, 7185, IDM), // 44 Wildflower Fest: id:source_festivalWildflower_progressionItem
    (44, 10051, IDM), // 45 Mini Gifting: id:source_miniGiftingPresent
    (44, 10052, IDM), // 45 Mini Gifting: id:source_miniGifting_tree
    (45, 10056, IDM), // 46 Rudi Targets: id:source_RudiRolePlay_MusicBoss
    (45, 10057, IDM), // 46 Rudi Targets: id:source_Rudi_skytarget
    (45, 10058, IDM), // 46 Rudi Targets: id:source_Rudi_skytarget2
    (46, 10060, IDM), // 47 Spirit Objects: id:source_spirit_candle
    (46, 10059, IDM), // 47 Spirit Objects: id:source_spirit_ampDeposit
    (46, 5888, IDM), // 47 Spirit Objects: id:source_floatingSpirit
    (47, 10055, IDM), // 48 Fossil Rubble: id:source_rubblePile_fossilHarvestable
    (48, 9608, IDM), // 49 Quest Objects: id:questItem_highWindmillTerminal
    (48, 9688, IDM), // 49 Quest Objects: id:questItem_lowWindmillTerminal
    (48, 10035, IDM), // 49 Quest Objects: id:questItem_villageOfferingShrineDock
    (48, 10036, IDM), // 49 Quest Objects: id:questItem_villageOfferingShrineMarket
    (48, 10037, IDM), // 49 Quest Objects: id:questItem_villageOfferingShrinePeak
    (48, 8158, IDM), // 49 Quest Objects: idp:source_onboarding_mannequin
    (48, 8159, IDM), // 49 Quest Objects: idp:source_onboarding_mannequin
    (48, 8160, IDM), // 49 Quest Objects: idp:source_onboarding_mannequin
];
