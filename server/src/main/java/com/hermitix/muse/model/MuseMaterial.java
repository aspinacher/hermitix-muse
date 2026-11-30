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
    private String ownerUserId = "";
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
    @JsonProperty("tags") public List<String> getTagList() {
        if (tags == null || tags.isBlank()) return List.of();
        return java.util.Arrays.stream(tags.split(",")).map(String::trim).filter(s -> !s.isEmpty()).toList();
    }
    public String getOwnerUserId() { return ownerUserId; }
    public void setOwnerUserId(String value) { ownerUserId = value == null ? "" : value; }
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
                && java.util.Objects.equals(tags, material.tags) && java.util.Objects.equals(ownerUserId, material.ownerUserId)
                && java.util.Objects.equals(createdAt, material.createdAt) && java.util.Objects.equals(updatedAt, material.updatedAt);
    }
    @Override public int hashCode() {
        return java.util.Objects.hash(id, category, name, summary, source, sourceUrl, tags, ownerUserId, createdAt, updatedAt);
    }
}
