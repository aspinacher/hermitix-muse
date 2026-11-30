package com.hermitix.muse.service;

import com.hermitix.muse.mapper.MuseCategoryMapper;
import com.hermitix.muse.mapper.MuseSettingMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseSetting;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * 运行时目录与业务配置读取：分类与配置全部来自数据库，每次调用重新读取，
 * 因此直接修改数据库（muse_category / muse_setting）后新的读取与抽卡立即可见。
 * 配置缺失、类型错误或超出许可范围时抛出 IllegalStateException（可读信息，不允许回退代码默认值）。
 */
public final class MuseRuntimeCatalog {
    private final MuseRepository repository;

    public MuseRuntimeCatalog(MuseRepository repository) { this.repository = repository; }

    /** 启用中的分类，按 sort_order、id 排序。 */
    public List<MuseCategory> categories() {
        return repository.mapper(MuseCategoryMapper.class).listEnabled();
    }

    /** 按 ID 取启用分类；未知或未启用分类对调用方等同于不存在。 */
    public MuseCategory category(String id) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("未知素材分类: " + id);
        MuseCategory category = repository.mapper(MuseCategoryMapper.class).findById(id.trim());
        if (category == null || !category.enabled()) throw new IllegalArgumentException("未知素材分类: " + id);
        return category;
    }

    /** 读取并校验一个整型配置：值必须在行内 min_value～max_value 之间。 */
    public int settingInt(String key) {
        MuseSetting setting = repository.mapper(MuseSettingMapper.class).findByKey(key);
        if (setting == null) throw configError("业务配置缺失: " + key + "（muse_setting 表缺少该键）");
        if (!"int".equalsIgnoreCase(setting.getValueType() == null ? "" : setting.getValueType().trim())) {
            throw configError("业务配置类型错误: " + key + " 应为 int，实际 " + setting.getValueType());
        }
        long value;
        try { value = Long.parseLong(setting.getSettingValue().trim()); }
        catch (RuntimeException failure) {
            throw configError("业务配置不是合法整数: " + key + "=" + setting.getSettingValue());
        }
        Long min = setting.getMinValue();
        Long max = setting.getMaxValue();
        if (min != null && value < min) throw configError(rangeMessage(key, value, min, max));
        if (max != null && value > max) throw configError(rangeMessage(key, value, min, max));
        if (value > Integer.MAX_VALUE || value < Integer.MIN_VALUE) {
            throw configError("业务配置超出整型范围: " + key + "=" + value);
        }
        return (int) value;
    }

    /** 全部配置的「键 → 值」快照（供 /api/muse/bootstrap 使用），任一行非法即失败。 */
    public Map<String, Long> settings() {
        Map<String, Long> result = new LinkedHashMap<>();
        for (MuseSetting setting : repository.mapper(MuseSettingMapper.class).listAll()) {
            String key = setting.getSettingKey();
            if (!"int".equalsIgnoreCase(setting.getValueType() == null ? "" : setting.getValueType().trim())) {
                throw configError("业务配置类型错误: " + key + " 应为 int，实际 " + setting.getValueType());
            }
            long value;
            try { value = Long.parseLong(setting.getSettingValue().trim()); }
            catch (RuntimeException failure) {
                throw configError("业务配置不是合法整数: " + key + "=" + setting.getSettingValue());
            }
            Long min = setting.getMinValue();
            Long max = setting.getMaxValue();
            if (min != null && value < min) throw configError(rangeMessage(key, value, min, max));
            if (max != null && value > max) throw configError(rangeMessage(key, value, min, max));
            result.put(key, value);
        }
        return result;
    }

    private static String rangeMessage(String key, long value, Long min, Long max) {
        return String.format(Locale.ROOT, "业务配置超出许可范围: %s=%d（许可 %s～%s）",
                key, value, min == null ? "无下限" : min, max == null ? "无上限" : max);
    }

    private static IllegalStateException configError(String message) {
        return new IllegalStateException(message);
    }
}
