# Geyser Spigot compatibility checks

Run `plugin-bench fetch <directory>` to populate the verified cache. The manifests pin SHA-512 over each complete download. GeyserMC publishes SHA-256 in its build API. Both hashes were checked when selecting these artifacts.

Run `plugin-bench suite <directory> hurricane geyser-extensions floodgate-sqlite` with `CALCITE_BENCH_NETWORK` pointing to the bench network policy. The Bedrock login requires GET access to Minecraft's discovery, OpenID configuration and key endpoints. The offline suite skips these scenarios.

* Hurricane 2.1 build 4 changes the bamboo collision shape and checks block placement. The two player positions in the test distinguish the centered footprint from Minecraft's position-dependent offset. In 26.4 the only declared static voxel shape on PointedDripstoneBlock is REQUIRED_SPACE_TO_DRIP_THROUGH_NON_SOLID_BLOCK. Its other geometry comes from SpeleothemBlock. Hurricane's startup message alone does not establish that it changed every dripstone collision shape.
* EmoteOffhand and ThirdPartyCosmetics have extension.yml descriptors. Geyser loads their JARs from `plugins/Geyser-Spigot/extensions/`. ThirdPartyCosmetics writes its provider configuration on GeyserPostInitializeEvent. Its SessionSkinApplyEvent handler only fetches cosmetics for version 4 UUIDs. Offline Java accounts have version 3 UUIDs.
* OptionalPack and IntegratedPack are Bedrock resource packs with manifest.json. Both go in [Geyser's packs directory](https://geysermc.org/wiki/geyser/packs/). Installing OptionalPack disables the automatic integrated copy in Geyser 2.12.2. The test installs both official downloads explicitly and verifies both UUIDs, versions and lengths on the wire.
* Floodgate discovers `plugins/floodgate/floodgate-sqlite-database.jar` and uses `linked-players.db`. The local linking check disables global linking and verifies the Java profile after a process restart and the original Bedrock profile after unlinking.

Run `plugin-bench standalone <directory>` with the release server beside the bench executable. The server starts with only PATH and HOME. The test requires live Mojang and Maven Central access. It uses loopback ports and self-signed Bedrock login for the local test client.

## Erosion

[Erosion 1.1 build 24](https://download.geysermc.org/v2/projects/erosion/versions/1.1/builds/24/downloads/erosion) has SHA-512 `41c25268ada82623ca3741c38130534805ea1caddbd33d9f2917e677c1ff3a0fa0e44d955ae63712ca59259446c22d465f93338e0bbc16bb445684a3ec3e4d26`.

The manifest names org.geysermc.erosion.bukkit.BukkitPlugin as Main-Class and declares the Mojang mapping namespace. The Bukkit descriptor plugin.yml declares Erosion 1.1-SNAPSHOT, API 1.13, soft dependency ViaVersion and main class org.geysermc.erosion.bukkit.ErosionBukkit. The class extends org.bukkit.plugin.java.JavaPlugin. The archive has no extension.yml.

Instructions 0 through 3 of ErosionBukkit.onEnable() look up the plugin named Geyser-Spigot through Bukkit.getPluginManager(). Only a null result branches to instruction 9. Instructions 4 through 8 throw IllegalStateException with the message “Erosion is completely unnecessary on a server with Geyser installed!” Geyser 2.12.2 build 1342 declares that exact plugin name. The guard rules out this combination on Paper 26.4 before any version-specific adapter selection. Servers without Geyser installed locally are outside this check.
