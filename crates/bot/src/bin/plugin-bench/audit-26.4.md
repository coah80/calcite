# Plugin bench on Minecraft Java 26.4

This run used Rust 1.100.0 on Linux, with `JAVA_HOME` unset. Both network modes use local test accounts. Offline installs an empty plugin policy. Online installs the supplied HTTP allowlist. Standalone starts in a fresh directory without a policy file. None of the runs disabled a plugin's version check.

The supplied verified cache had TAB 6.2.1. An isolated cache reused those inputs by symlink except for the newly pinned, SHA-512-verified TAB 6.3.0. The original cache and policy were unchanged. See [version evidence](compatibility.md) for CoreProtect and TAB.

## Gameplay checks

| Case | Observed result |
| --- | --- |
| Projectile | Two arrows hit Sam while EssentialsX dev protected players from PvP after login. The arrow owned by Alex left Sam at 20 health. The skeleton's arrow reduced health to 17. The combat listener read Alex, reassigned ownership to Sam, checked the UUID and cleared it to null. |
| Death and respawn | The body had been removed when the listener read world `world`, X 0.5, dead true and health 0. After respawn it read dead false and health 20. LuckPerms reported Sam online in the overworld with `world=world` after 4.2 seconds on the death screen. |
| BetterStructures | With WorldEdit installed, 2.7.17 finished startup, reported its version, toggled build warnings twice and opened the setup inventory with the Structure Packs and Module Packs entries. The separate WorldEdit scenario edited real blocks. No third-party structure pack was installed. |
| TAB | With LuckPerms, the client received the header and footer, a team prefix, Sam and Alex joining teams, the player-list objective and score, a count of two and Alex's removal. The test also reloaded TAB. |
| AxTrade | Two players completed a five-diamond trade in both modes. The reported online null pointer exception did not reproduce even on the starting revision. A separate online run without the seeded translation file also completed and counted five diamonds in Alex's inventory. No AxTrade-specific workaround was added. |
| DNS | The offline resolver rejected `api.geysermc.org` before system lookup. The open resolver returned addresses for that hostname. Policy tests cover an exact allowed host, a different plugin, a subdomain and a suffix lookalike. The Java string socket constructor keeps an unresolved address on lookup failure. Direct address lookup and connection to the unresolved socket report `UnknownHostException`. |

The gameplay scenario uses moving arrows with explicit owner UUIDs. It does not depend on skeleton AI. Unit coverage also checks snowballs, tridents, fireballs, wind charges and both potion types. The new methods cover ownership, bounce and the two flight flags. Forced-hit APIs are outside these tests.

## Bench timing

With concurrent synchronous chunk writes, Multiverse could hit the 25-second login deadline. During one stall the chunk I/O thread was in `folio_wait_bit_common` and the server thread was waiting. A join after startup writes completed took about a second. Disposable test worlds now use `sync-chunk-writes=false`, as in the server's network parity tests. The four Multiverse cases passed in 6.02 to 7.85 seconds in a focused run. The login deadline and production save settings are unchanged.

## Verification

`$R/verified` denotes the isolated cache for corpus and suite runs. The network file was a symlink to the supplied policy. Fixtures and standalone used the original cache. The full corpus ran serially. Both suites ran with three workers. Verbose logging was enabled for the four full runs to count warnings.

| Command | Exit | Result |
| --- | --- | --- |
| `cargo +1.100.0 build --release -j 4 -p calcite-server -p calcite-bot --bin calcite-server --bin plugin-bench` | 0 | Finished `release` profile [optimized] target(s) in 6.16s |
| `cargo +1.100.0 test -j 4 -p calcite-plugins` | 0 | 49 passed, 0 failed, 0 doc tests |
| `cargo +1.100.0 test -j 4 -p calcite-bot --bin plugin-bench` | 0 | 14 passed, 0 failed |
| `cargo +1.100.0 test -j 4 -p calcite-server --bin calcite-server game::plugins::` | 0 | 3 passed, 0 failed, 15 filtered out |
| `CALCITE_TEST_DNS_HOST=api.geysermc.org cargo +1.100.0 test -j 4 -p calcite-plugins network::` | 0 | 9 passed, 0 failed, 40 filtered out |
| `target/release/plugin-bench fixtures $R/verified/geyser.jar` | 0 | 14 passed including all three message backends |
| `target/release/plugin-bench corpus $R/verified` | 1 | corpus 70/88 passed |
| `CALCITE_BENCH_NETWORK=$R/test.yml target/release/plugin-bench corpus $R/verified` | 1 | corpus 82/88 passed |
| `CALCITE_BENCH_JOBS=3 target/release/plugin-bench suite $R/verified` | 0 | suite 78/78 passed, 12 online cases skipped |
| `CALCITE_BENCH_JOBS=3 CALCITE_BENCH_NETWORK=$R/test.yml target/release/plugin-bench suite $R/verified` | 0 | suite 90/90 passed |
| `target/release/plugin-bench standalone $R/verified` | 0 | Mojang discovery and encrypted Bedrock login succeeded. 14 Maven Central downloads verified. Two-way chat and WorldEdit passed. Clean shutdown. |
| `git diff --check` | 0 | No output |
| `find target/release/build -name '*.a' -o -name '*.o'` | 0 | No output |
| `ldd target/release/calcite-server` | 0 | linux-vdso.so.1, libgcc_s.so.1, libm.so.6, libc.so.6, ld-linux-x86-64.so.2 |

All 43 changed or new Rust files scanned clean for comments and `unsafe`. No JNI, JVM, C linkage or process launches were added. The four affected crates inherit `unsafe_code = "forbid"`. Cargo still warns about missing workspace lint inheritance in the unrelated console, byte-compare and reparse manifests.

The six focused cases (editing, structures, tablist, death-context, projectile and trading) passed 6/6 offline and 6/6 online with zero server errors. The final scenario-only rebuild preserved the server SHA-256. An earlier 77/78 offline run queried GrimAC before it had stored Alex's session. The bundled database.yml template sets a 1,000 ms write flush interval. Waiting 3.5 seconds before querying reproduced the expected current session without relaxing either assertion. Earlier stressed runs also logged lost datastore ownership, recovery or skipped shutdown writes. These tests do not establish long-term database durability.

## Corpus failures

| Cases | Offline | Online |
| --- | --- | --- |
| `coreprotect` | 25.0 CE refuses 26.4 | Same |
| `erosion` | Build 24 expects a String or MinecraftKey field in the custom payload packet. See [the bytecode evidence](geyser.md#erosion). | Same |
| `essentialsx`, `essentialsx-spawn` | Stable 2.22.0 reports an unsupported server version. The version service is blocked. | Same. The allowed comparison URL targets the development build. |
| `bettermessages` | Update request denied | Update endpoint returned HTTP 503 |
| `geyser-velocity` | Mojang discovery denied, encryption unavailable | All four plugins enabled and RakNet answered. The policy excludes `api.geysermc.org`. Velocity logs the denied lookup and parsing the close reason as JSON as two errors. |
| `geyser`, `geyser-bungeecord` | Mojang discovery denied, encryption unavailable | Passed with skin lookup and close warnings |
| `ajleaderboards`, `deluxemenus`, `placeholderapi` | PlaceholderAPI could not fetch its malware hash list | Passed |
| `essentialsx-dev`, `essentialsx-spawn-dev`, `quickshop-hikari` | Essentials version request denied | Passed |
| `axtrade`, `grimac`, `rocketjoin-bungee`, `skript` | GitHub asset download, Grim update, Spigot update and GitHub releases respectively denied | Passed |

The corpus starts each jar with its dependencies and a fresh data directory. The AxTrade gameplay scenario seeds a translation file and the Essentials projectile scenario disables update checks. An unseeded offline launch can still record a network error even when gameplay passes.

## Warning inventory

Repeated messages are grouped by cause. The counts below refer to server log levels. Some plugins print additional warnings in chat or at INFO level.

| Source | Observations |
| --- | --- |
| Server | Each local test boot warns in four lines about offline username authentication. Other warnings include ticks running behind and fallback system chat after a player has already closed the channel. |
| Multiverse | The plugin cannot see `server.properties`, `config/paper-global.yml` or `bukkit.yml` and skips default generators. It adjusts two unsafe spawn locations at (0, −60, 0). Unrecognized events are `PlayerAdvancementCriterionGrantEvent`, `PreCreatureSpawnEvent`, `PlayerSetSpawnEvent`, `PlayerSpawnChangeEvent` and `EntityPortalReadyEvent`. The inventory scenario can warn that a bed is missing. |
| Essentials | First-run Adventure locale conversion, missing userdata and creation of motd.txt. Failed checks report the build identifier. Allowed checks report a newer development build and download URL. |
| ViaVersion | Update check blocked. Without ViaBackwards there are no supported newer clients for this server version. The accompanying messages link to setup, ViaBackwards, ViaRewind and support. Standalone found 5.13.2 available for 5.13.0. |
| Geyser | Loopback binding limits NetherNet. Native WebRTC is unavailable. Locale assets, update checks and skin DNS can be blocked. Spigot flags the old ViaVersion. BungeeCord reports slow startup. Proxy tests can warn about disabled Xbox validation and the deprecated direct-connection setting. Standalone detects OptionalPack and disables the integrated pack. |
| QuickShop-Hikari | Creates config.yml, gui.yml and interaction.yml and attempts tax account creation. CrowdinOTA failed. Virtual displays require a compatible ProtocolLib or PacketEvents backend. |
| DeluxeMenus and CoreProtect | DeluxeMenus has no working NMS hook for `nbt_int`, `nbt_ints`, `nbt_string` or `nbt_strings`. Its sample menu uses deprecated `data`. CoreProtect requests a native DuckDB JDBC driver before checking the server version. |
| Optional integrations | NetworkJoinMessages lacks LuckPerms and PAPIProxyBridge. SetHomeGUI lacks PlaceholderAPI. Strings and ItemEdit lack Vault. TAB without a permissions plugin sorts Sam last because group `none` is absent from its list. RocketJoin reports PlaceholderAPI unavailable on BungeeCord. FancyNpcs lacks a MineSkin key. ChunkyBorder has no saved borders. CombatLog has logout punishment disabled. |
| Network and updates | PlaceholderAPI expansion information, ajLeaderboards, BetterMessages, CombatLog, GSit, NBTAPI, PacketEvents, SimpleTPA, Strings and Veinminer report failed checks. PacketEvents logs an empty warning with a version parse exception caused by its denied GitHub request. Chat or INFO also reports update failures for AuraSkills, FancyHolograms, FancyNpcs, MiniMOTD, PingCommand, InstantRestock, InventoryRollbackPlus and PlaceholderAPI. Fancy version checks contact the Fancy repository, Hangar, FancySpaces and Modrinth. |

| Run | WARN lines | Of those, local authentication notices | ERROR lines |
| --- | ---: | ---: | ---: |
| Offline corpus | 467 | 352 | 17 |
| Online corpus | 478 | 352 | 10 |
| Offline suite | 546 | 432 | 0 |
| Online suite | 734 | 500 | 11 |
| Standalone | 8 | 0 | 0 |

The online suite expects one Geyser-Spigot child pipeline error for a deliberately invalid Bedrock signature. The two Velocity boots each log three disabled Xbox authentication messages, one missing native WebRTC message and one denied locale download. In the online corpus the Velocity check expects only the WebRTC and locale errors. Two further errors from the skin API make that case fail. No failure was excluded from the corpus totals.

Both suites also logged two block destruction position mismatches at (10, −60, 12) and (10, −60, 13). The verbose corpus runs logged three tick delays and two closed-channel chat deliveries each. Earlier runs also showed intermittent Minecraft Services Discovery timeouts fetching authentication keys.

## Changed files

| Directory | Files |
| --- | --- |
| `crates/bot/src/bin/plugin-bench/` | `audit-26.4.md`, `compatibility.md`, `corpus.txt`, `scenarios.txt`, `server.rs`, `suite.rs` |
| `crates/bot/src/bin/plugin-bench/fixtures/` | `actions.rs`, `combat.rs` |
| `crates/plugins/src/api/` | `adventure.rs`, `block_data.rs`, `codecs.rs`, `commands.rs`, `entities.rs`, `enums.rs`, `internals.rs`, `login.rs`, `mod.rs`, `packets.rs`, `registry.rs` |
| `crates/plugins/src/api/entities/` | `projectile.rs`, `types.rs` |
| `crates/plugins/src/api/packets/` | `channel.rs`, `component.rs`, `scores.rs`, `team.rs` |
| `crates/plugins/src/api/packets/channel/` | `bootstrap.rs` |
| `crates/plugins/src/api/proxy/` | `channels.rs`, `mod.rs`, `network.rs` |
| `crates/plugins/src/api/registry/` | `blocks.rs`, `game.rs` |
| `crates/plugins/src/java/guava/` | `collections.rs` |
| `crates/plugins/src/java/` | `members.rs`, `netty.rs` |
| `crates/plugins/src/java/members/` | `catalog.rs` |
| `crates/plugins/src/java/netty/` | `transfer.rs` |
| `crates/plugins/src/java/network/` | `address.rs`, `transport.rs` |
| `crates/plugins/src/` | `lib.rs`, `packets.rs`, `world.rs` |
| `crates/protocol/src/play/` | `teams.rs` |
| `crates/server/src/game/plugins/` | `combat.rs`, `mod.rs`, `packets.rs`, `projectile.rs`, `worlds.rs` |
