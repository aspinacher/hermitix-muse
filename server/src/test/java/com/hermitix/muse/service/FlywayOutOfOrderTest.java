package com.hermitix.muse.service;

import org.flywaydb.core.Flyway;
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.Connection;
import java.sql.DriverManager;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.*;

/**
 * Flyway 迁移策略回归（依据《数据库迁移序列定稿》的 V10 预留号段）：
 * 正例——生产配置（outOfOrder=true）在存量库已迁到高版本后，补写低版本迁移脚本仍可成功补执行；
 * 反例——默认配置（outOfOrder=false）在同一场景直接校验失败（Detected resolved migration not applied）。
 * 该场景正是《定稿》「V10 实施时沿用编号 10」所依赖的前提。
 */
class FlywayOutOfOrderTest {
    @Test void reservedVersionSlotCanBeFilledLater() throws Exception {
        Path migrations = Files.createTempDirectory("muse-flyway-probe");
        String url = "jdbc:h2:mem:muse-flyway-" + UUID.randomUUID() + ";MODE=MySQL;DB_CLOSE_DELAY=-1";
        try (Connection connection = DriverManager.getConnection(url, "sa", "")) {
            Files.writeString(migrations.resolve("V1__base.sql"), "CREATE TABLE probe_base (id VARCHAR(16) NOT NULL);");
            Files.writeString(migrations.resolve("V15__later.sql"), "CREATE TABLE probe_later (id VARCHAR(16) NOT NULL);");
            String location = "filesystem:" + migrations.toAbsolutePath().toString().replace('\\', '/');
            // 第一步：存量库先迁到高版本 V15（模拟已上线数据库）。
            Flyway.configure().dataSource(url, "sa", "").locations(location)
                    .baselineOnMigrate(true).table("flyway_schema_history_probe").load().migrate();

            // 第二步：补写预留号段 V10（模拟《定稿》V10 后续实施）。
            Files.writeString(migrations.resolve("V10__reserved.sql"), "CREATE TABLE probe_reserved (id VARCHAR(16) NOT NULL);");

            // 反例判据：默认配置（outOfOrder=false）必须失败——这正是原实现的真实风险。
            Exception failure = assertThrows(Exception.class, () -> Flyway.configure()
                    .dataSource(url, "sa", "").locations(location)
                    .baselineOnMigrate(true).table("flyway_schema_history_probe").load().migrate(),
                    "默认 Flyway 配置对晚到的低版本迁移必须校验失败");
            assertTrue(String.valueOf(failure.getMessage()).contains("V10")
                            || String.valueOf(failure.getMessage()).contains("resolved migration"),
                    "失败原因须指向 V10 号段或 resolved migration，实际: " + failure.getMessage());

            // 正例判据：生产配置（outOfOrder=true）必须成功补执行，V10 记入迁移历史。
            Flyway.configure().dataSource(url, "sa", "").locations(location)
                    .baselineOnMigrate(true).outOfOrder(true)
                    .table("flyway_schema_history_probe").load().migrate();
            var applied = Flyway.configure().dataSource(url, "sa", "").locations(location)
                    .baselineOnMigrate(true).outOfOrder(true)
                    .table("flyway_schema_history_probe").load()
                    .info().applied();
            boolean v10Applied = java.util.Arrays.stream(applied).anyMatch(item -> item.getVersion() != null
                    && "10".equals(item.getVersion().getVersion()));
            assertTrue(v10Applied, "V10 必须被补执行并记入迁移历史");
        } finally {
            try (var stream = Files.list(migrations)) {
                for (Path file : stream.toList()) Files.deleteIfExists(file);
            }
            Files.deleteIfExists(migrations);
        }
    }

    @Test void productionFlywayConfigEnablesOutOfOrder() {
        var configuration = MuseDataAccess.flywayConfig(
                new com.zaxxer.hikari.HikariDataSource(), "flyway_schema_history_muse", "classpath:db/migration");
        assertTrue(configuration.isOutOfOrder(),
                "生产 Flyway 必须开启 outOfOrder，否则《定稿》预留的 V10 号段无法补执行");
    }
}
