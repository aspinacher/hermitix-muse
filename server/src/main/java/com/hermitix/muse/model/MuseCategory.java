package com.hermitix.muse.model;

import java.util.Arrays;
import java.util.List;

public enum MuseCategory {
    CHARACTER("character", "虚构人物", "职业、缺陷与秘密鲜明的人物原型", "🎭", "虚构人物 角色"),
    HISTORICAL_FIGURE("historical-figure", "历史名人", "可改编进故事的真实历史人物", "📜", "历史人物"),
    WEAPON("weapon", "武器", "古今武器与幻想武装", "⚔️", "武器"),
    PROP("prop", "道具", "能推动剧情的器物、工具与信物", "🧭", "器物 工具"),
    PLANT("plant", "植物", "具有形态、习性或象征意义的植物", "🌿", "植物"),
    ANIMAL("animal", "动物", "现实动物与奇幻生物灵感", "🐉", "动物"),
    CLOTHING("clothing", "服装", "时代、地域与身份鲜明的服饰", "👘", "服装 服饰"),
    ATTRACTION("attraction", "旅游景点", "适合作为故事场景的旅游目的地", "🏝️", "旅游景点"),
    LANDMARK("landmark", "名胜古迹", "承载历史与空间记忆的名胜古迹", "🏛️", "名胜古迹"),
    WORLD("world", "虚构世界", "具有规则、冲突与风貌的世界设定", "🌌", "虚构世界"),
    FACTION("faction", "势力组织", "拥有目标、资源和内部矛盾的组织", "🏰", "虚构组织"),
    EVENT("event", "情节事件", "可用于开场、转折或冲突升级的事件", "⚡", "文学 情节");

    private final String id;
    private final String label;
    private final String description;
    private final String icon;
    private final String searchQuery;
    MuseCategory(String id, String label, String description, String icon, String searchQuery) {
        this.id = id; this.label = label; this.description = description; this.icon = icon; this.searchQuery = searchQuery;
    }
    public String id() { return id; }
    public String label() { return label; }
    public String description() { return description; }
    public String icon() { return icon; }
    public String searchQuery() { return searchQuery; }
    public static List<String> ids() { return Arrays.stream(values()).map(MuseCategory::id).toList(); }
    public static MuseCategory fromId(String id) {
        return Arrays.stream(values()).filter(c -> c.id.equals(id)).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("未知素材分类: " + id));
    }
}
