# Minecraft Java 26.4 plugin checks

## CoreProtect Community Edition

The [Modrinth versions](https://modrinth.com/plugin/coreprotect/versions) and [upstream releases](https://github.com/PlayPro/CoreProtect/releases) checked on 2026-12-17 end at 25.0. The pinned [CoreProtect-CE-25.0.jar](https://modrinth.com/plugin/coreprotect/version/PTDli43x) disables itself in both network modes with `Minecraft 26.4 is not supported.` Its SHA-512 is `b133bc0b06f267928a8ba0ce2e7ac8fea657db234b06185fa6ab620b5366f2688eaff7ba2a88d64c418d86c0fe1f7ce0211bc0cd38dd522288aa03010b17b911`.

In the jar, `net.coreprotect.CoreProtect.onEnable` calls `PluginInitializationService.initializePlugin` at instruction 9. Instruction 1 there invokes `net.coreprotect.services.VersionCheckService.performVersionChecks`. Instructions 86–106 compare the Minecraft version with `26.3` via `VersionUtils.newVersion`, check `VersionUtils.isCommunityEdition`, log `VERSION_INCOMPATIBLE` and return false. These numbers are instruction indices. The separate native DuckDB JDBC 1.4.5.0 warning precedes this check. No block logging, lookup or rollback runs on this build.

## TAB

The earlier 6.2.1 jar rejected versions after 26.3. The manifest now pins [TAB 6.3.0](https://github.com/NEZNAMY/TAB/releases/tag/6.3.0) from [Modrinth](https://modrinth.com/plugin/tab-was-taken/version/OhuNIUO2). Use `plugin-bench fetch <fresh-directory> tab-was-taken luckperms` for a cache containing the new jar. The verifier refuses to overwrite a previous download with a different digest.
