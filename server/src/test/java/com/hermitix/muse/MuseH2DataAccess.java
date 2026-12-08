package com.hermitix.muse;

import com.hermitix.muse.service.MuseRepository;
import com.zaxxer.hikari.HikariConfig;
import com.zaxxer.hikari.HikariDataSource;
import org.apache.ibatis.mapping.Environment;
import org.apache.ibatis.session.Configuration;
import org.apache.ibatis.session.SqlSession;
import org.apache.ibatis.session.SqlSessionFactory;
import org.apache.ibatis.session.SqlSessionFactoryBuilder;
import org.apache.ibatis.transaction.jdbc.JdbcTransactionFactory;
import org.flywaydb.core.Flyway;
import org.flywaydb.core.api.MigrationVersion;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import java.sql.Connection;
import java.util.Collection;
import java.util.List;
import java.util.UUID;

public final class MuseH2DataAccess implements MuseRepository {
    private final HikariDataSource dataSource;
    private final SqlSessionFactory factory;

    private MuseH2DataAccess() {
        HikariConfig config = new HikariConfig();
        config.setJdbcUrl("jdbc:h2:mem:muse" + UUID.randomUUID().toString().replace("-", "") + ";MODE=MySQL;DB_CLOSE_DELAY=-1");
        config.setUsername("sa");
        config.setPassword("");
        config.setMaximumPoolSize(4);
        dataSource = new HikariDataSource(config);
        try (Connection ignored = dataSource.getConnection()) {
            Configuration configuration = new Configuration();
            configuration.setEnvironment(new Environment("muse-test", new JdbcTransactionFactory(), dataSource));
            configuration.setMapUnderscoreToCamelCase(true);
            factory = new SqlSessionFactoryBuilder().build(configuration);
        } catch (Exception failure) {
            dataSource.close();
            throw new IllegalStateException(failure);
        }
    }

    private final ThreadLocal<SqlSession> activeSession = new ThreadLocal<>();

    public static MuseH2DataAccess start() { return new MuseH2DataAccess(); }
    public void migrate() {
        // 与生产共用 Flyway 配置单一真源（含 outOfOrder=true）：测试库与生产库迁移策略必须一致，
        // 否则「生产启动失败、测试通过」的假绿会出现（见《数据库迁移序列定稿》V10 预留号段）。
        com.hermitix.muse.service.MuseDataAccess.flywayConfig(dataSource, "flyway_schema_history_muse_test",
                        "classpath:db/migration")
                .baselineVersion(MigrationVersion.fromVersion("0")).load().migrate();
    }
    /** 测试专用：直接执行 SQL，用于模拟「绕过服务层直接修改数据库」的场景。 */
    public void executeStatement(String sql) {
        try (Connection connection = dataSource.getConnection(); java.sql.Statement statement = connection.createStatement()) {
            statement.execute(sql);
        } catch (Exception failure) {
            throw new IllegalStateException("测试 SQL 执行失败: " + sql, failure);
        }
    }
    public void registerMappers(Collection<Class<?>> classes) { classes.forEach(factory.getConfiguration()::addMapper); }
    @Override @SuppressWarnings("unchecked") public <T> T mapper(Class<T> type) {
        return (T) Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[]{type}, (proxy, method, args) -> {
            SqlSession transaction = activeSession.get();
            if (transaction != null) {
                try { return method.invoke(transaction.getMapper(type), args); }
                catch (InvocationTargetException failure) { throw failure.getCause() == null ? failure : failure.getCause(); }
            }
            try (SqlSession session = factory.openSession(true)) {
                try { return method.invoke(session.getMapper(type), args); }
                catch (InvocationTargetException failure) { throw failure.getCause() == null ? failure : failure.getCause(); }
            }
        });
    }
    @Override public <T> T inTransaction(java.util.function.Supplier<T> work) {
        if (activeSession.get() != null) return work.get();
        try (SqlSession session = factory.openSession(false)) {
            activeSession.set(session);
            try {
                T result = work.get();
                session.commit();
                return result;
            } catch (RuntimeException failure) {
                session.rollback();
                throw failure;
            } finally {
                activeSession.remove();
            }
        }
    }
    @Override public void close() { dataSource.close(); }
}
