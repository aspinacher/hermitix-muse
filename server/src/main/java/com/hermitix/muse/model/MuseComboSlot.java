package com.hermitix.muse.model;

/**
 * 组合槽位（V13）：组合中的一个搭配位置。
 * 候选来源 = entryIds（显式词条）/ categoryId（分类）/ tagFilterJson（维度约束）至少一种非空（服务端校验）。
 * tagFilterJson 与偏好 tagRule 同构：{"include":[],"exclude":[]}。
 */
public class MuseComboSlot {
    private String comboId;
    private int slotIndex;
    private String name;
    private String categoryId;
    private String tagFilterJson;
    private String entryIdsJson;
    private int count;

    public String getComboId() { return comboId; }
    public void setComboId(String value) { comboId = value; }
    public int getSlotIndex() { return slotIndex; }
    public void setSlotIndex(int value) { slotIndex = value; }
    public String getName() { return name; }
    public void setName(String value) { name = value; }
    public String getCategoryId() { return categoryId; }
    public void setCategoryId(String value) { categoryId = value; }
    public String getTagFilterJson() { return tagFilterJson; }
    public void setTagFilterJson(String value) { tagFilterJson = value; }
    public String getEntryIdsJson() { return entryIdsJson; }
    public void setEntryIdsJson(String value) { entryIdsJson = value; }
    public int getCount() { return count; }
    public void setCount(int value) { count = value; }
}
