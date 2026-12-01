package com.hermitix.muse.model;

/** 分类档案字段定义（V11）：展示标题从桌面端硬编码迁入数据库，新增分类只加行。 */
public class MuseCategoryField {
    private String categoryId;
    private String fieldKey;
    private String label;
    private String fieldType;
    private int sortOrder;
    private boolean required;

    public String getCategoryId() { return categoryId; }
    public void setCategoryId(String value) { categoryId = value; }
    public String getFieldKey() { return fieldKey; }
    public void setFieldKey(String value) { fieldKey = value; }
    public String getLabel() { return label; }
    public void setLabel(String value) { label = value; }
    public String getFieldType() { return fieldType; }
    public void setFieldType(String value) { fieldType = value; }
    public int getSortOrder() { return sortOrder; }
    public void setSortOrder(int value) { sortOrder = value; }
    public boolean isRequired() { return required; }
    public void setRequired(boolean value) { required = value; }
}
