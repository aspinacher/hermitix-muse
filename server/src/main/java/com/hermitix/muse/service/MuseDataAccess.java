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

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import java.sql.Connection;

public final class MuseDataAccess implements MuseRepository {
    private final HikariDataSource dataSource;
    private final SqlSessionFactory factory;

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
        Flyway.configure().dataSource(dataSource).locations("classpath:db/migration")
                .baselineOnMigrate(true).table("flyway_schema_history_muse").load().migrate();
    }
    @Override @SuppressWarnings("unchecked") public <T> T mapper(Class<T> type) {
        return (T) Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[]{type}, (proxy, method, args) -> {
            try (SqlSession session = factory.openSession(true)) {
                try { return method.invoke(session.getMapper(type), args); }
                catch (InvocationTargetException failure) { throw failure.getCause() == null ? failure : failure.getCause(); }
            }
        });
    }
    @Override public void close() { dataSource.close(); }
}
