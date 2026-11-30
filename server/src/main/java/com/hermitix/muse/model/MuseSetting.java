package com.hermitix.muse.model;

/**
 * 运行时业务配置行（muse_setting）：值、类型与许可范围都由数据库提供。
 * 缺失、类型错误或越界时由 MuseRuntimeCatalog 抛出可读错误，不允许静默回退到代码默认值。
 */
public final class MuseSetting {
    private String settingKey;
    private String settingValue;
    private String valueType;
    private Long minValue;
    private Long maxValue;
    private String description;

    public String getSettingKey() { return settingKey; }
    public void setSettingKey(String settingKey) { this.settingKey = settingKey; }
    public String getSettingValue() { return settingValue; }
    public void setSettingValue(String settingValue) { this.settingValue = settingValue; }
    public String getValueType() { return valueType; }
    public void setValueType(String valueType) { this.valueType = valueType; }
    public Long getMinValue() { return minValue; }
    public void setMinValue(Long minValue) { this.minValue = minValue; }
    public Long getMaxValue() { return maxValue; }
    public void setMaxValue(Long maxValue) { this.maxValue = maxValue; }
    public String getDescription() { return description; }
    public void setDescription(String description) { this.description = description; }
}
