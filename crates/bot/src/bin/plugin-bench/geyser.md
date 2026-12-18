# Geyser compatibility checks

Run `plugin-bench fetch <directory>` to populate the verified cache. The manifests pin SHA-512 over each complete download. GeyserMC publishes SHA-256 in its build API. Both hashes were checked when selecting these artifacts.

Run `plugin-bench suite <directory> hurricane geyser-extensions floodgate-sqlite` with `CALCITE_BENCH_NETWORK` pointing to the bench network policy. The Bedrock login requires GET access to Minecraft's discovery, OpenID configuration and key endpoints. The offline suite skips these scenarios.

* Hurricane 2.1 build 4 changes the bamboo collision shape and checks block placement. The two player positions in the test distinguish the centered footprint from Minecraft's position-dependent offset. In 26.4.1 the only declared static voxel shape on PointedDripstoneBlock is REQUIRED_SPACE_TO_DRIP_THROUGH_NON_SOLID_BLOCK. Its other geometry comes from SpeleothemBlock. Hurricane's startup message alone does not establish that it changed every dripstone collision shape.
* EmoteOffhand and ThirdPartyCosmetics have extension.yml descriptors. Geyser loads their JARs from `plugins/Geyser-Spigot/extensions/`. ThirdPartyCosmetics writes its provider configuration on GeyserPostInitializeEvent. Its SessionSkinApplyEvent handler only fetches cosmetics for version 4 UUIDs. Offline Java accounts have version 3 UUIDs.
* OptionalPack and IntegratedPack are Bedrock resource packs with manifest.json. Both go in [Geyser's packs directory](https://geysermc.org/wiki/geyser/packs/). Installing OptionalPack disables the automatic integrated copy in Geyser 2.12.2. The test installs both official downloads explicitly and verifies both UUIDs, versions and lengths on the wire.
* Floodgate discovers `plugins/floodgate/floodgate-sqlite-database.jar` and uses `linked-players.db`. The local linking check disables global linking and verifies the Java profile after a process restart and the original Bedrock profile after unlinking.

Run `plugin-bench standalone <directory>` with the release server beside the bench executable. The server starts with only PATH and HOME. The test requires live Mojang and Maven Central access. It uses loopback ports and self-signed Bedrock login for the local test client.

## Velocity and BungeeCord

Run `plugin-bench suite <directory> floodgate-velocity floodgate-bungee geyser-velocity geyser-bungeecord` with the same GET permissions as Geyser-Spigot. The policy keys come from the plugin descriptors, `geyser` for Velocity and `Geyser-BungeeCord` for BungeeCord. Both proxies use `floodgate` for Floodgate. The two Floodgate cases also run offline. They compare the generated key before and after a restart, run `/floodgate` as an operator and verify the UUID from an encrypted handshake. Floodgate's `WhitelistCommand.shouldRegister` excludes proxy configurations.

The Geyser cases use the matching proxy build of Floodgate plus ViaVersion and ViaBackwards. The plugin reads Calcite's live Java address from Velocity's bound address or BungeeCord's listener. The bench allocates the UDP ports and installs the official game locale. It disables Xbox validation only inside the temporary test server. Each scenario checks RakNet player counts before and after a restart and exercises Bedrock 2259 Play, commands and two-way chat over loopback TCP.

Velocity logs five expected errors on each test boot. Three lines warn that Xbox validation is disabled. One reports that the optional native WebRTC transport could not load. The plugin cannot inspect the host process maps to identify libc, and Calcite disallows native libraries. The last line reports that the launcher metadata refresh is blocked by the network policy. The bench supplies `en_us.json` from the verified game archive. Each diagnostic must match in full exactly once. Any additional error still fails the case. The working Bedrock transport here is RakNet.

## Erosion

[Erosion 1.1 build 24](https://download.geysermc.org/v2/projects/erosion/versions/1.1/builds/24/downloads/erosion) has SHA-512 `41c25268ada82623ca3741c38130534805ea1caddbd33d9f2917e677c1ff3a0fa0e44d955ae63712ca59259446c22d465f93338e0bbc16bb445684a3ec3e4d26`.

The manifest names org.geysermc.erosion.bukkit.BukkitPlugin as Main-Class and declares the Mojang mapping namespace. The Bukkit descriptor plugin.yml declares Erosion 1.1-SNAPSHOT, API 1.13, soft dependency ViaVersion and main class org.geysermc.erosion.bukkit.ErosionBukkit. The class extends org.bukkit.plugin.java.JavaPlugin. The archive has no extension.yml.

Instructions 0 through 3 of ErosionBukkit.onEnable() look up the plugin named Geyser-Spigot through Bukkit.getPluginManager(). Only a null result branches to instruction 9. Instructions 4 through 8 throw IllegalStateException with the message “Erosion is completely unnecessary on a server with Geyser installed!” Geyser 2.12.2 build 1342 declares that exact plugin name. The guard rules out this combination on Paper 26.4.1 before any version-specific adapter selection.

### Standalone Bukkit on 26.4

Running only Erosion reports `Base world accessor type: AdapterWorldAccessor{WorldAdapter_v766}`. The last packaged Paper adapter is `org.geysermc.geyser.adapters.paper.v766.WorldAdapter_v766`. Spigot adapters end at `v1_20_R4`. Selection of v766 succeeds, so the absence of a 778 adapter alone does not explain the failure.

With the default plugin messaging transport, `ErosionBukkit.onEnable` instruction 39 initializes `CustomPayloadInterceptor`. Its static initializer calls `findCustomPayloadClass` at instruction 0 and `findGetChannel` at instruction 2. The first lookup resolves `net.minecraft.network.protocol.common.ServerboundCustomPayloadPacket`. The two predicates in `findGetChannel` require a nonstatic field whose type is String or whose simple name is MinecraftKey. The 26.4.1 packet is a record with one instance field, `CustomPacketPayload payload`. Neither predicate combination can match. Instruction 9 throws from `Optional.orElseThrow` before the ByteBuf lookup or the `erosion:msg` registration at onEnable instructions 45 through 48. Renaming fields cannot change their types. This rules out build 24's Bukkit plugin channel on 26.4.1. The optional Unix socket transport takes a different branch and was outside this check.
