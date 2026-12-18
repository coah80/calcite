# Minecraft Java 26.4.1 plugin checks

## Protocol 779

The benchmark pins ViaVersion 5.13.3 snapshot build 1167 and ViaBackwards 5.13.2. ViaVersion identifies the server as 26.4.1 (779). ViaBackwards translates the 26.3 client in `old-client` and Geyser's Java connection. A 26.4 client (778) joined alongside a 26.4.1 client (779) and both saw the same players in `/list`. The standalone test verified encrypted Bedrock login, player lists and chat in both directions.

The other updated pins are EssentialsX and EssentialsXSpawn 2.22.1 snapshot build 34, FancyHolograms 3.0.0 snapshot 97, FancyNpcs 2.12.1+387, InvSee++ 0.31.25, AxGraves 1.34.0 and AxTrade 1.30.0. The verifier rejects older files with the same names. Use `plugin-bench fetch <fresh-directory>` for a new cache.

AxGraves 1.33.0 and AxTrade 1.29.0 bundled an AxAPI version table ending at protocol 778 and rejected 779 at startup. AxGraves 1.34.0 and AxTrade 1.30.0 add 26.4.1 and download AxAPI `2.3.0-DEV-NEW-VERSION-7`, whose table maps 779 to the `v26_4` adapter.

PacketEvents 2.15.1 and the copy bundled with GrimAC 2.3.75-23fdef7 warn that their version tables end at 26.4. Grim reports `Version: 26.4` for a 779 client. The `grim` scenario checks this separately from the server status, which reports 26.4.1.

## JourneyMap 26.4.1-6.0.12

The Paper companion builds the world ID and player codecs during server load. The plugin list alone missed a failure in that handler. The `journeymap` scenario checks the version payload on both logins, grants operator status to trigger waypoint permission updates and checks the plugin list after reconnecting. The benchmark also checks the server log for handler and shutdown errors.

Calcite stores the world ID in the overworld's persistent plugin data. The plugin file sandbox still applies to migration from older standalone data files.

## InventoryRollbackPlus 1.8.6

The [Modrinth versions](https://modrinth.com/plugin/inventoryrollbackplus/versions) and [upstream commits](https://github.com/TechnicallyCoded/Inventory-Rollback-Plus/commits) checked on 2026-12-18 end at 1.8.6. It looks up `v26_4_1` in its `MCVersion` enum, which ends at `v26_4`. The lookup returns null and `onEnable` calls `toBukkitVersion` on that result. The `rollback` scenario cannot run until an upstream release adds 26.4.1.

## CoreProtect Community Edition

The [Modrinth versions](https://modrinth.com/plugin/coreprotect/versions) and [upstream releases](https://github.com/PlayPro/CoreProtect/releases) checked on 2026-12-17 end at 25.0. The pinned [CoreProtect-CE-25.0.jar](https://modrinth.com/plugin/coreprotect/version/PTDli43x) disabled itself in the offline check with `Minecraft 26.4.1 is not supported.` Its SHA-512 is `b133bc0b06f267928a8ba0ce2e7ac8fea657db234b06185fa6ab620b5366f2688eaff7ba2a88d64c418d86c0fe1f7ce0211bc0cd38dd522288aa03010b17b911`.

In the jar, `net.coreprotect.CoreProtect.onEnable` calls `PluginInitializationService.initializePlugin` at instruction 9. Instruction 1 there invokes `net.coreprotect.services.VersionCheckService.performVersionChecks`. Instructions 86–106 compare the Minecraft version with `26.3` via `VersionUtils.newVersion`, check `VersionUtils.isCommunityEdition`, log `VERSION_INCOMPATIBLE` and return false. These numbers are instruction indices. The separate native DuckDB JDBC 1.4.5.0 warning precedes this check. No block logging, lookup or rollback runs on this build.

## TAB

The earlier 6.2.1 jar rejected versions after 26.3. The manifest now pins [TAB 6.3.0](https://github.com/NEZNAMY/TAB/releases/tag/6.3.0) from [Modrinth](https://modrinth.com/plugin/tab-was-taken/version/OhuNIUO2). Use `plugin-bench fetch <fresh-directory> tab-was-taken luckperms` for a cache containing the new jar. The verifier refuses to overwrite a previous download with a different digest.

## ExcellentCrates 7.4.0 and nightcore 2.17.2

The particle adapter in [nightcore 2.17.2](https://cdn.modrinth.com/data/Y4NRwMW5/versions/8a2ddltn/nightcore-2.17.2.jar) targets an older Minecraft method. In `su/nightexpress/engine/bukkit/particle/nms/NmsParticleHandles.resolve`, instructions 279–292 call `Class.getMethod` for `ParticleArgument.readParticle(StringReader, HolderLookup.Provider)`. [ExcellentCrates 7.4.0](https://cdn.modrinth.com/data/TdefKtjL/versions/GpnyVPrC/ExcellentCrates-7.4.0.jar) uses this adapter for `EffectsFeature`.

The [26.4.1 server](https://piston-data.mojang.com/v1/objects/20079a472e74225dc17f924ae69eb7710b372f58/server.jar) contains a game jar with SHA-256 `806f583879ef42ce53b9f2bc27d4af5334168e1d1a6ce39112cfa5c9421aca5f`. Its only `net/minecraft/commands/arguments/ParticleArgument.readParticle` descriptor is `(Lnet/minecraft/nbt/TagParser;Lcom/mojang/brigadier/StringReader;Lnet/minecraft/core/particles/ParticleType;Lnet/minecraft/core/HolderGetter$Provider;)Lnet/minecraft/core/particles/ParticleOptions;`. The [Paper 26.4 patches](https://github.com/PaperMC/Paper/tree/8e3e4c95a16a56368d7c466a7225ca67d4e40a97/paper-server/patches) contain no change to that method. This mismatch affects effects initialization even when the server enables both plugins.

The live run reached instruction 292 and raised `NoSuchMethodException` for the two-parameter method. ExcellentCrates logged `Failed to install EffectsFeature`. The benchmark treats that as a server error.

The following probe loads one virtual key and one crate. The client received a chest with `excellentcrates:crate_id` set to `test` and saw a balance of three virtual keys. All command assertions passed. The probe exits with a failure because the server logged the effects error during startup.

```sh
target/release/plugin-bench play "$R/verified" excellentcrates \
  'seed ExcellentCrates/objects/key/test.yml base: {virtual: true}' \
  'seed ExcellentCrates/objects/key/test.yml display: {name: Ticket}' \
  'seed ExcellentCrates/objects/crate/test.yml base: {permission_required: false}' \
  'seed ExcellentCrates/objects/crate/test.yml display: {name: Treasure}' \
  'join Sam' \
  'console op Sam' \
  'expect Sam Made Sam a server operator' \
  'Sam /cratekey give Sam test 2' \
  'expect Sam You have been given x2 Ticket.' \
  'Sam /crate give Sam test 1' \
  'expect Sam inventory 36 minecraft:chest x1' \
  'expect Sam excellentcrates:crate_id' \
  'expect Sam You have received x1 Treasure.' \
  'Sam /cratekey give Sam test 1' \
  'expect Sam You have been given x1 Ticket.' \
  'Sam /cratekey balance' \
  'expect Sam Ticket: I: x0 / V: x3 / U: x0' \
  'quit Sam' \
  'wait 1200'
```

## NexusAuctionHouse 2.5.0

The `auction` scenario uses NexusCore 2.3.0, VaultUnlocked and EssentialsX. NexusCore calls `Utils.loadWebConfig` on every startup, including restarts with a saved configuration. Instruction 31 calls `URL.openStream` before the plugin merges the remote defaults. Both plugins also check their translation files online. The scenario disables automatic updates and leaves network access under the operator’s control.

Run `CALCITE_BENCH_NETWORK=crates/bot/src/bin/plugin-bench/auction-network.yml target/release/plugin-bench suite "$R/verified" auction` for the isolated test. The supplied benchmark policy allows both plugins to contact synkdev.cc and to fetch their respective English translations. A full suite reports a skip if either plugin lacks a grant. Selecting the case explicitly without both grants reports an error.

## AuthMeReloaded 6.0.2-SNAPSHOT b2793

The `authentication` scenario uses AuthMe’s command interface with both dialog settings disabled. It checks command restrictions before registration, after logout and after a server restart.

The `authentication-dialog` scenario keeps AuthMe’s default Paper dialogs. On join the client receives a `ClientboundShowDialogPacket` carrying the `Register` multi-action dialog, with password and confirmation inputs and a `register $(password) $(confirm)` command template. Running that command registers and logs the player in, after which AuthMe closes the dialog with `ClientboundClearDialogPacket`. A player that quits keeps its last state on the disconnected `CraftPlayer`, so AuthMe’s quit handler can restore it without errors.

## squaremap 1.4.4

The pinned [squaremap-paper-mc26.3-1.4.4.jar](https://cdn.modrinth.com/data/PFb7ZqK6/versions/YqUtyFYN/squaremap-paper-mc26.3-1.4.4.jar) has SHA-512 `77fe28a4d669fcfc6e2ff83655086799e599f43d031b140f58b61eca76b70040664b54282b63dda5fd457a28d3b967eadd7f7bea47f7be61118e1e6ea8d91bba`. Its manifest records commit `71aac24`, target Minecraft `26.3` and the `mojang` mappings namespace.

In `xyz.jpenilla.squaremap.paper.SquaremapPaperBootstrap.onEnable`, instruction 1 calls `checkCompatibility`. Instructions 14–16 in that method check the mappings. Instructions 45–48 compare the server and target Minecraft versions. On a Mojang-mapped server the mismatch takes the warning path at 49–85 and returns true at 86–87. On Calcite 26.4.1 the jar printed the warning and continued to Guice initialization at instruction 18 of `onEnable`. The version check permits this combination.

The `squaremap` case fetches the homepage, the world list and the Overworld settings including spawn over HTTP. It then runs `/squaremap radiusrender minecraft:overworld 16`, which reads chunks through the Moonrise chunk scheduler and `LevelChunkSection` palettes. The render finishes all 9 chunks in 4 regions with no errors, and the zoom 3 tile `/tiles/minecraft_overworld/3/0_0.png` is served as a PNG with HTTP 200. The case binds the same port again after shutdown.

## Chunky and Chunksmith

The `pregen` and `chunksmith` cases generate nine chunks away from spawn, restart the server and check the stored chunks in the region files. A second player sends chat during a larger job before the operator pauses and cancels it. The Chunksmith generation case disables LOD output. The separate `chunk-http` case starts the default LOD listener, checks HTTP 404 for an invalid chunk path and binds the port again after shutdown. It does not check a rendered LOD file.

## ChestShop b484

The `chest-shop` case uses EssentialsX through Vault. A player edits a wall sign attached to a stocked chest. The buyer attempts a purchase without funds and again with a full inventory. The case checks the rejection messages, balances and chest contents, then clears space and buys two diamonds for $10. After restart it checks the sign, stock and buyer balance before selling the two diamonds back for $5. The final chest count is 32 and the two balances are $95 and $5.

## Geyser skin uploads

The WebSocket client in `FloodgateSkinUploader` requests `TLSv1.2`. A full HTTPS origin grant for `https://api.geysermc.org` permits the TLS connection and WebSocket upgrade. An HTTP grant limited to GET does not authorize raw TLS streams. With the origin granted, a debug run received HTTP 101 and a text frame. That checks the WebSocket connection. It does not establish that a player skin was uploaded.

## EconomyShopGUI 7.4.0

The `gui-shop` case opens a single Ores section with a diamond priced at $10 to buy and $5 to sell. It uses the real category, item and confirmation screens. After buying one diamond the player reconnects after restart with that diamond and $90. A right click opens the sell screen. The case checks the $95 balance and verifies that no diamonds remain. EssentialsX supplies the Vault economy. The case disables navigation bars that fetch player skins and puts an empty command alias list in the plugin’s data directory.

## BlueMap 5.31

The corpus pins the Spigot build. It enables on Calcite 26.4.1 and recommends the Paper build. With default paths, loading and closing the logger fail with `AccessDeniedException` because the plugin tries to access files outside its data directory.

The Paper build loads and shuts down with no errors when its configuration keeps every path inside `plugins/BlueMap`: `data` and `log.file` in `core.conf`, `webroot` and `log.file` in `webserver.conf` and `webapp.conf`, and `root` in `storages/file.conf`. With `accept-download: false` it reports that the client download has not been accepted and stays unloaded.

A temporary run set `accept-download: true` and granted BlueMap only Maven Central, `GET https://piston-meta.mojang.com` and `GET https://piston-data.mojang.com`. BlueMap downloaded the 26.4 client jar into its data folder, loaded its resources, loaded the `minecraft`, `minecraft_the_nether` and `minecraft_the_end` maps and bound its web server to loopback. Resource loading ran on the server thread and held it for about 57 seconds. Each map’s region-file watch service then failed with `AccessDeniedException`, because the sandbox does not let plugins watch the live world folders. The fresh world had no region files yet, so no update task or tile render started. The suite itself never accepts the client download terms or keeps a client jar.

World access for map readers is limited to directory metadata and read-only region files named `r.<x>.<z>.mca` in loaded dimensions. This does not grant permission to write to the world folder.

## spark 1.10.202 (Bukkit)

`spark tps` prints TPS and system and process CPU use. CPU, memory and thread figures come from the JMX management beans, which read `/proc` for CPU load and memory. Disk figures come from `Files.getFileStore`. `spark health` and `spark health --memory` read `TimingsManager.hiddenConfigs` and build the protobuf health report. Both commands then try to upload the report to `spark-usercontent.lucko.me` and open a live viewer on `spark-usersockets.lucko.me`. The benchmark’s `plugins/network.yml` grants neither host, so the upload ends with an `IOException` and spark logs one error per report. The plugin is not in the corpus, so no scenario covers it.

## ProtocolLib 5.5.0-SNAPSHOT f23b365

ProtocolLib now gets past its Guava use: `Ticker`, `ComparisonChain`, `Ordering` and the reflective `CacheBuilder` lookups in `SafeCacheBuilder`. Loading stops at a `NoSuchFieldError` for `ConfigurationProtocols.SERVERBOUND_TEMPLATE`. ProtocolLib builds its packet registry by reflecting over the vanilla `SimpleUnboundProtocol` templates, and Calcite does not model those internals.

## DecentHolograms 2.10.2

The plugin’s version table ends at `v26_2`. On Calcite 26.4 it logged `Unsupported server version: PAPER 26.4` and disabled itself. This build has no 26.4.1 adapter.

## Emotecraft 3.6.0-b.build.182

[Paper build 182](https://modrinth.com/plugin/emotecraft/version/gummoss8) fails at instruction 0 of `BukkitWrapper.onLoad` with `NoSuchFieldError` for `ServerboundCustomPayloadPacket.STREAM_CODEC`. Instructions 1–3 use `StreamCodecUtils.getThis` and `replaceFallback` to read the compiler-generated `this$0` field and rewrite `val$fallback` through a trusted VarHandle. The replacement calls `DiscardedPayload.codec` with a 1,048,576-byte limit. Calcite decodes these packets in Rust with a 32,767-byte limit and has no Java codec object to patch. The plugin never reaches command registration.

## JourneyMap 26.4.1-6.0.12

[The Paper build](https://modrinth.com/plugin/journeymap/version/CAl1ZnhQ) bundles Common Network. It enables, registers channels and accepts Sam’s 6.0.12 handshake. At server load, `WorldIdData.<clinit>` fails at instruction 1. The join handler fails at the same instruction in `journeymap.common.nbt.PlayerData.<clinit>`. Both call `RecordCodecBuilder.create`. Running `/jm waypoint create Home minecraft:overworld 1 64 1 ff0000 Sam` reaches `WaypointIcon.<clinit>`, where instruction 9 invokes `RecordCodecBuilder.mapCodec`.

`PlayerData` uses `Products$P13.apply` to build its settings codec, constructs a `SavedDataType` for `journeymap:player_settings` at instruction 17 and calls `SavedDataStorage.computeIfAbsent` in `get` at instruction 4. Calcite lacks the Java record codecs and their integration with persistent world data.

## CalcMod 1.6.0

Arithmetic and shaped and shapeless crafting calculations work. An unknown recipe key returns null from Bukkit's `getRecipe`. In [the Paper build](https://modrinth.com/plugin/calcmod/version/ZaI1Ynaa), `Craft.lambda$register$1` passes that result directly to `Craft.execute` at instruction 19. Instruction 1 calls `getClass` on the missing recipe and throws `NullPointerException`.
