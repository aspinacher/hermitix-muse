package com.hermitix.muse.service;

import com.hermitix.muse.MuseConfig;
import com.hermitix.muse.mapper.MuseMappers;
import com.zaxxer.hikari.HikariConfig;
import com.zaxxer.hikari.HikariDataSource;
import org.apache.ibatis.mapping.Environment;
import org.apache.ibatis.session.Configuration;
import org.apache.ibatis.session.SqlSession;
import org.apache.ibatis.session.SqlSessionFactory;
import org.apache.ibatis.session.SqlSessionFactoryBuilder;
import org.apache.ibatis.transaction.jdbc.JdbcTransactionFactory;
import org.flywaydb.core.Flyway;

import javax.sql.DataSource;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import java.sql.Connection;

public final class MuseDataAccess implements MuseRepository {
    private final HikariDataSource dataSource;
    private final SqlSessionFactory factory;
    /** 事务进行中的会话（线程内）：事务内的 mapper 调用复用它，从而共享一个提交单元。 */
    private final ThreadLocal<SqlSession> activeSession = new ThreadLocal<>();

    public MuseDataAccess(MuseConfig config) {
        HikariConfig hikari = new HikariConfig();
        hikari.setJdbcUrl(config.jdbcUrl());
        hikari.setUsername(config.jdbcUser());
        hikari.setPassword(config.jdbcPassword());
        hikari.setMaximumPoolSize(8);
        hikari.setPoolName("hermitix-muse");
        dataSource = new HikariDataSource(hikari);
        try (Connection ignored = dataSource.getConnection()) {
            Configuration configuration = new Configuration();
            configuration.setEnvironment(new Environment("hermitix-muse", new JdbcTransactionFactory(), dataSource));
            configuration.setMapUnderscoreToCamelCase(true);
            factory = new SqlSessionFactoryBuilder().build(configuration);
            factory.getConfiguration().addMappers("com.hermitix.muse.mapper");
            for (Class<?> mapper : MuseMappers.all()) {
                if (!factory.getConfiguration().hasMapper(mapper)) throw new IllegalStateException("Mapper 未注册: " + mapper.getName());
            }
        } catch (Exception failure) {
            dataSource.close();
            throw new IllegalStateException("Muse 数据库初始化失败", failure);
        }
    }

    public void migrate() {
        flywayConfig(dataSource, "flyway_schema_history_muse", "classpath:db/migration").load().migrate();
    }

    /**
     * Flyway 配置单一真源（生产与测试共用）：
     * outOfOrder(true) —— 本项目按《数据库迁移序列定稿》预留 V10 号段（V11 先于 V10 实施），
     * Flyway 默认 outOfOrder=false 会把「晚到的低版本迁移」判为校验失败（Detected resolved migration
     * not applied to database: 10），存量库直接启动失败；开启后低版本迁移仍可正常补执行。
     */
    public static org.flywaydb.core.api.configuration.FluentConfiguration flywayConfig(
            DataSource dataSource, String historyTable, String... locations) {
        return Flyway.configure().dataSource(dataSource).locations(locations)
                .baselineOnMigrate(true).outOfOrder(true).table(historyTable);
    }

    @Override @SuppressWarnings("unchecked") public <T> T mapper(Class<T> type) {
        return (T) Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[]{type}, (proxy, method, args) -> {
            SqlSession transaction = activeSession.get();
            if (transaction != null) {
                // 事务进行中：复用同一会话（不自动提交），由 inTransaction 统一提交/回滚。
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
        if (activeSession.get() != null) return work.get(); // 嵌套事务：复用外层会话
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
