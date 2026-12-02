package com.hermitix.muse.model;

import com.fasterxml.jackson.annotation.JsonIgnore;
import com.fasterxml.jackson.annotation.JsonProperty;
import java.time.LocalDateTime;
import java.util.List;

public final class MuseMaterial {
    private String id;
    private String category;
    private String name;
    private String summary;
    private String source;
    private String sourceUrl;
    private String tags;
    /** 词条状态（V12）：ENABLED=可参与抽卡池；DISABLED=停用（装载过滤，内容仍可查看）。对所有来源词条开放切换。 */
    private String status = "ENABLED";
    private String ownerUserId = "";
    private String seedBatch;
    private String appearance;
    private String personality;
    private String background;
    private String abilities;
    private String habits;
    private String relations;
    /** 档案七·当前状态：虚构类=人物处境/事态进展，真实类=现状；未提供为空（V5 迁移加列，不回填）。 */
    private String currentStatus;
    /** 组合通道（V13/P2）响应装饰：该词条所属组合槽位名；仅组合抽卡结果填充，非数据列、不参与值语义。 */
    private String slotName;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;
    public String getId() { return id; }
    public void setId(String value) { id = value; }
    public String getCategory() { return category; }
    public void setCategory(String value) { category = value; }
    public String getName() { return name; }
    public void setName(String value) { name = value; }
    public String getSummary() { return summary; }
    public void setSummary(String value) { summary = value; }
    public String getSource() { return source; }
    public void setSource(String value) { source = value; }
    public String getSourceUrl() { return sourceUrl; }
    public void setSourceUrl(String value) { sourceUrl = value; }
    @JsonIgnore public String getTags() { return tags; }
    @JsonIgnore public void setTags(String value) { tags = value; }
    public String getStatus() { return status; }
    public void setStatus(String value) { status = value; }
    @JsonProperty("tags") public List<String> getTagList() {
        if (tags == null || tags.isBlank()) return List.of();
        return java.util.Arrays.stream(tags.split(",")).map(String::trim).filter(s -> !s.isEmpty()).toList();
    }
    public String getOwnerUserId() { return ownerUserId; }
    public void setOwnerUserId(String value) { ownerUserId = value == null ? "" : value; }
    /** 预埋批次标识：V4 起builtin 素材归属批次 v4-llm-20261130；自定义/联网素材为空。 */
    public String getSeedBatch() { return seedBatch; }
    public void setSeedBatch(String value) { seedBatch = value; }
    public String getAppearance() { return appearance; }
    public void setAppearance(String value) { appearance = value; }
    public String getPersonality() { return personality; }
    public void setPersonality(String value) { personality = value; }
    public String getBackground() { return background; }
    public void setBackground(String value) { background = value; }
    public String getAbilities() { return abilities; }
    public void setAbilities(String value) { abilities = value; }
    public String getHabits() { return habits; }
    public void setHabits(String value) { habits = value; }
    public String getRelations() { return relations; }
    public void setRelations(String value) { relations = value; }
    public String getCurrentStatus() { return currentStatus; }
    public void setCurrentStatus(String value) { currentStatus = value; }
    public String getSlotName() { return slotName; }
    public void setSlotName(String value) { slotName = value; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime value) { createdAt = value; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime value) { updatedAt = value; }

    /** 值语义相等：素材可能从数据库反复读取，两次读取是不同实例，但代表同一条记录。 */
    @Override public boolean equals(Object other) {
        if (this == other) return true;
        if (!(other instanceof MuseMaterial material)) return false;
        return java.util.Objects.equals(id, material.id) && java.util.Objects.equals(category, material.category)
                && java.util.Objects.equals(name, material.name) && java.util.Objects.equals(summary, material.summary)
                && java.util.Objects.equals(source, material.source) && java.util.Objects.equals(sourceUrl, material.sourceUrl)
                && java.util.Objects.equals(tags, material.tags) && java.util.Objects.equals(status, material.status)
                && java.util.Objects.equals(ownerUserId, material.ownerUserId)
                && java.util.Objects.equals(seedBatch, material.seedBatch)
                && java.util.Objects.equals(appearance, material.appearance) && java.util.Objects.equals(personality, material.personality)
                && java.util.Objects.equals(background, material.background) && java.util.Objects.equals(abilities, material.abilities)
                && java.util.Objects.equals(habits, material.habits) && java.util.Objects.equals(relations, material.relations)
                && java.util.Objects.equals(currentStatus, material.currentStatus)
                && java.util.Objects.equals(createdAt, material.createdAt) && java.util.Objects.equals(updatedAt, material.updatedAt);
    }
    @Override public int hashCode() {
        return java.util.Objects.hash(id, category, name, summary, source, sourceUrl, tags, status, ownerUserId,
                seedBatch, appearance, personality, background, abilities, habits, relations, currentStatus, createdAt, updatedAt);
    }
}
