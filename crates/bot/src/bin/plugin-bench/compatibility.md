# Minecraft Java 26.4 plugin checks

## CoreProtect Community Edition

The [Modrinth versions](https://modrinth.com/plugin/coreprotect/versions) and [upstream releases](https://github.com/PlayPro/CoreProtect/releases) checked on 2026-12-17 end at 25.0. The pinned [CoreProtect-CE-25.0.jar](https://modrinth.com/plugin/coreprotect/version/PTDli43x) disables itself in both network modes with `Minecraft 26.4 is not supported.` Its SHA-512 is `b133bc0b06f267928a8ba0ce2e7ac8fea657db234b06185fa6ab620b5366f2688eaff7ba2a88d64c418d86c0fe1f7ce0211bc0cd38dd522288aa03010b17b911`.

In the jar, `net.coreprotect.CoreProtect.onEnable` calls `PluginInitializationService.initializePlugin` at instruction 9. Instruction 1 there invokes `net.coreprotect.services.VersionCheckService.performVersionChecks`. Instructions 86–106 compare the Minecraft version with `26.3` via `VersionUtils.newVersion`, check `VersionUtils.isCommunityEdition`, log `VERSION_INCOMPATIBLE` and return false. These numbers are instruction indices. The separate native DuckDB JDBC 1.4.5.0 warning precedes this check. No block logging, lookup or rollback runs on this build.

## TAB

The earlier 6.2.1 jar rejected versions after 26.3. The manifest now pins [TAB 6.3.0](https://github.com/NEZNAMY/TAB/releases/tag/6.3.0) from [Modrinth](https://modrinth.com/plugin/tab-was-taken/version/OhuNIUO2). Use `plugin-bench fetch <fresh-directory> tab-was-taken luckperms` for a cache containing the new jar. The verifier refuses to overwrite a previous download with a different digest.

## ExcellentCrates 7.4.0 and nightcore 2.17.2

The particle adapter in [nightcore 2.17.2](https://cdn.modrinth.com/data/Y4NRwMW5/versions/8a2ddltn/nightcore-2.17.2.jar) targets an older Minecraft method. In `su/nightexpress/engine/bukkit/particle/nms/NmsParticleHandles.resolve`, instructions 279–292 call `Class.getMethod` for `ParticleArgument.readParticle(StringReader, HolderLookup.Provider)`. [ExcellentCrates 7.4.0](https://cdn.modrinth.com/data/TdefKtjL/versions/GpnyVPrC/ExcellentCrates-7.4.0.jar) uses this adapter for `EffectsFeature`.

The [26.4 server](https://piston-data.mojang.com/v1/objects/61082a6d523bb729ae1e775a0c3c74bdee576c27/server.jar) contains a game jar with SHA-256 `1f599a361965ad5026d7398d4109713217d0507e1b7b13acb8192a0a860279c7`. Its only `net/minecraft/commands/arguments/ParticleArgument.readParticle` descriptor is `(Lnet/minecraft/nbt/TagParser;Lcom/mojang/brigadier/StringReader;Lnet/minecraft/core/particles/ParticleType;Lnet/minecraft/core/HolderGetter$Provider;)Lnet/minecraft/core/particles/ParticleOptions;`. The [Paper 26.4 patches](https://github.com/PaperMC/Paper/tree/8e3e4c95a16a56368d7c466a7225ca67d4e40a97/paper-server/patches) contain no change to that method. This mismatch affects effects initialization even when the server enables both plugins.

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

The `authentication` scenario uses AuthMe’s command interface with both dialog settings disabled. It checks command restrictions before registration, after logout and after a server restart. The default post-join dialog still requires Paper’s `DialogBase.builder(Component)` API.

## squaremap 1.4.4

The pinned [squaremap-paper-mc26.3-1.4.4.jar](https://cdn.modrinth.com/data/PFb7ZqK6/versions/YqUtyFYN/squaremap-paper-mc26.3-1.4.4.jar) has SHA-512 `77fe28a4d669fcfc6e2ff83655086799e599f43d031b140f58b61eca76b70040664b54282b63dda5fd457a28d3b967eadd7f7bea47f7be61118e1e6ea8d91bba`. Its manifest records commit `71aac24`, target Minecraft `26.3` and the `mojang` mappings namespace.

In `xyz.jpenilla.squaremap.paper.SquaremapPaperBootstrap.onEnable`, instruction 1 calls `checkCompatibility`. Instructions 14–16 in that method check the mappings. Instructions 45–48 compare the server and target Minecraft versions. On a Mojang-mapped server the mismatch takes the warning path at 49–85 and returns true at 86–87. On Calcite 26.4 the jar printed the warning and continued to Guice initialization at instruction 18 of `onEnable`. The version check permits this combination.

The `squaremap` case fetches the homepage, the world list and the Overworld settings including spawn over HTTP. It binds the same port again after shutdown. A separate `/squaremap radiusrender minecraft:overworld 16` run reached `PaperChunkSnapshotProvider.asyncSnapshot` and failed at instruction 2 on `ServerLevel.moonrise$getChunkTaskScheduler()`. The case covers the web server and generated settings. Terrain tiles remain unverified.

## Chunky and Chunksmith

The `pregen` and `chunksmith` cases generate nine chunks away from spawn, restart the server and check the stored chunks in the region files. A second player sends chat during a larger job before the operator pauses and cancels it. The Chunksmith generation case disables LOD output. The separate `chunk-http` case starts the default LOD listener, checks HTTP 404 for an invalid chunk path and binds the port again after shutdown. It does not check a rendered LOD file.

## ChestShop b484

The `chest-shop` case uses EssentialsX through Vault. A player edits a wall sign attached to a stocked chest. The buyer attempts a purchase without funds and again with a full inventory. The case checks the rejection messages, balances and chest contents, then clears space and buys two diamonds for $10. After restart it checks the sign, stock and buyer balance before selling the two diamonds back for $5. The final chest count is 32 and the two balances are $95 and $5.

## Geyser skin uploads

The WebSocket client in `FloodgateSkinUploader` requests `TLSv1.2`. A full HTTPS origin grant for `https://api.geysermc.org` permits the TLS connection and WebSocket upgrade. An HTTP grant limited to GET does not authorize raw TLS streams. With the origin granted, a debug run received HTTP 101 and a text frame. That checks the WebSocket connection. It does not establish that a player skin was uploaded.

## EconomyShopGUI 7.4.0

The `gui-shop` case opens a single Ores section with a diamond priced at $10 to buy and $5 to sell. It uses the real category, item and confirmation screens. After buying one diamond the player reconnects after restart with that diamond and $90. A right click opens the sell screen. The case checks the $95 balance and verifies that no diamonds remain. EssentialsX supplies the Vault economy. The case disables navigation bars that fetch player skins and puts an empty command alias list in the plugin’s data directory.

## BlueMap 5.31

The Spigot build starts on Calcite 26.4 and recommends the Paper build. The temporary test used a loopback web server, plugin-local storage and an explicitly authorized download of the 26.4 client. With the Overworld configured, the server watchdog stopped three runs during resource loading after a 60-second tick. The third used one render thread with mod resource scanning disabled. No terrain tile or HTTP response was verified. The corpus contains the plugin only. The benchmark does not accept the client download terms or retain a client jar.

World access for map readers is limited to directory metadata and read-only region files named `r.<x>.<z>.mca` in loaded dimensions. This does not grant permission to write to the world folder.
