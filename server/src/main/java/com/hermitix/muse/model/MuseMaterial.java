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
}
