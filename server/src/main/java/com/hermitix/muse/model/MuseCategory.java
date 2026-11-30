package com.hermitix.muse.model;

/**
 * 素材分类的数据库模型：分类定义、显示信息与联网检索词全部来自 muse_category 表。
 * 0.3.0 起不再是枚举；新增分类或修改名称只改数据库，不改代码。
 */
public final class MuseCategory {
    private final String id;
    private final String label;
    private final String description;
    private final String icon;
    private final String searchQuery;
    private final int sortOrder;
    private final boolean enabled;

    public MuseCategory(String id, String label, String description, String icon, String searchQuery, int sortOrder, boolean enabled) {
        this.id = id; this.label = label; this.description = description;
        this.icon = icon; this.searchQuery = searchQuery; this.sortOrder = sortOrder; this.enabled = enabled;
    }
    public String id() { return id; }
    public String label() { return label; }
    public String description() { return description; }
    public String icon() { return icon; }
    public String searchQuery() { return searchQuery; }
    public int sortOrder() { return sortOrder; }
    public boolean enabled() { return enabled; }
}
