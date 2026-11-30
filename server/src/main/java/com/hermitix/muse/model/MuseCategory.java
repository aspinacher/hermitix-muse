package com.hermitix.muse.model;

/**
 * 素材分类的数据库模型：分类定义、显示信息与联网检索词全部来自 muse_category 表。
 * 0.3.0 起不再是枚举；新增分类或修改名称只改数据库，不改代码。
 * content_kind：real=真实类（联网补全为主、预埋须校验真实性），fiction=虚构类（预埋为主、池不足时回退生成）。
 */
public final class MuseCategory {
    private final String id;
    private final String label;
    private final String description;
    private final String icon;
    private final String searchQuery;
    private final int sortOrder;
    private final boolean enabled;
    private final String contentKind;

    public MuseCategory(String id, String label, String description, String icon, String searchQuery, int sortOrder, boolean enabled, String contentKind) {
        this.id = id; this.label = label; this.description = description;
        this.icon = icon; this.searchQuery = searchQuery; this.sortOrder = sortOrder; this.enabled = enabled;
        this.contentKind = contentKind == null || contentKind.isBlank() ? "real" : contentKind;
    }
    public String id() { return id; }
    public String label() { return label; }
    public String description() { return description; }
    public String icon() { return icon; }
    public String searchQuery() { return searchQuery; }
    public int sortOrder() { return sortOrder; }
    public boolean enabled() { return enabled; }
    /** real=真实类，fiction=虚构类；回退生成与报错策略按此区分。 */
    public String contentKind() { return contentKind; }
    public boolean fiction() { return "fiction".equals(contentKind); }
}
