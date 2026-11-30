package com.hermitix.muse.model;

/**
 * 回退生成词库行：category + slot + text 是组合单位，sort_order 保证稳定排序。
 * muse_vocab 是回退生成的功能配置（改库即时生效），不是成品素材；
 * 成品素材统一经模板组合并校验后写入 muse_material。
 */
public class MuseVocab {
    private Long id;
    private String category;
    private String slot;
    private String text;
    private int sortOrder;
    private boolean enabled;

    public Long getId() { return id; }
    public void setId(Long id) { this.id = id; }
    public String getCategory() { return category; }
    public void setCategory(String category) { this.category = category; }
    public String getSlot() { return slot; }
    public void setSlot(String slot) { this.slot = slot; }
    public String getText() { return text; }
    public void setText(String text) { this.text = text; }
    public int getSortOrder() { return sortOrder; }
    public void setSortOrder(int sortOrder) { this.sortOrder = sortOrder; }
    public boolean isEnabled() { return enabled; }
    public void setEnabled(boolean enabled) { this.enabled = enabled; }
}