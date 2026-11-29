<script setup lang="ts">
import { t } from '../../../shared/i18n'
import { computed, ref, watch } from 'vue'
import {
  IconCheck,
  IconMinus,
  IconPalette,
  IconPlus,
  IconRefresh,
  IconSearch,
} from '@tabler/icons-vue'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseSelectControl from '../../../design-system/BaseSelectControl.vue'
import {
  DEFAULT_PROJECT_DISPLAY_STYLE,
  GRAPH_EDGE_ROUTINGS,
  GRAPH_THEME_IDS,
  GRAPH_THEMES,
  normalizeProjectDisplayStyle,
  resolveEdgeRouting,
} from '../../../shared/domain/displayStyle'
import { getPrimaryName } from '../../../shared/domain/personNames'
import { relationTopologyLabels, sortRelationTypes } from '../../../shared/domain/relationTypes'
import type {
  GraphEdgeRouting,
  GraphThemeId,
  Person,
  ProjectDisplayStyle,
  RelationType,
} from '../../../shared/domain/types'
import type { GraphDensity } from './FamilyGraph.vue'
import type { CanvasLayoutMode, TreeMode } from '../model/buildVisibleGraph'

const props = withDefaults(defineProps<{
  mode: TreeMode
  canvasLayout?: CanvasLayoutMode
  showAssociations?: boolean
  associationTypeFilter?: string
  relationTypes?: RelationType[]
  displayStyle?: ProjectDisplayStyle
  generationsUp: number
  generationsDown: number
  density: GraphDensity
  people: Person[]
  centerPersonId: string
  personSearch: string
  searchResults: Person[]
  searchState: 'idle' | 'loading' | 'ready' | 'error'
  searchError: string
  searchTotal: number
  collapsedCount: number
  zoomLevel: number
}>(), {
  canvasLayout: 'tree',
  showAssociations: true,
  associationTypeFilter: '',
  relationTypes: () => [],
  displayStyle: () => ({ ...DEFAULT_PROJECT_DISPLAY_STYLE }),
})

const emit = defineEmits<{
  updateMode: [value: TreeMode]
  updateCanvasLayout: [value: CanvasLayoutMode]
  updateShowAssociations: [value: boolean]
  updateAssociationTypeFilter: [value: string]
  updateDisplayStyle: [value: ProjectDisplayStyle]
  updateGenerationsUp: [value: number]
  updateGenerationsDown: [value: number]
  updateDensity: [value: GraphDensity]
  updatePersonSearch: [value: string]
  jump: [personId: string]
  locate: [personId: string]
  retrySearch: []
  relayout: []
  clearCollapsed: []
  zoomIn: []
  zoomOut: []
  zoomTo: [zoomLevel: number]
}>()

const searchDismissed = ref(false)
const resultList = ref<HTMLElement>()
const stylePopover = ref<HTMLDetailsElement>()
const densityPopover = ref<HTMLDetailsElement>()
const showSearchResults = computed(() => Boolean(props.personSearch.trim()) && !searchDismissed.value)
const activeDisplayStyle = computed(() => normalizeProjectDisplayStyle(props.displayStyle))
const activeTheme = computed(() => GRAPH_THEMES[activeDisplayStyle.value.theme])
const resolvedRouting = computed(() =>
  resolveEdgeRouting(activeDisplayStyle.value.theme, activeDisplayStyle.value.edgeRouting))
const routingLabels: Record<GraphEdgeRouting, () => string> = {
  auto: () => t('跟随风格'),
  orthogonal: () => t('正交折线'),
  bezier: () => t('平滑流线'),
}
const sortedRelationTypes = computed(() => {
  const sorted = sortRelationTypes(props.relationTypes)
  return [
    ...sorted.filter((item) => item.topology === 'association'),
    ...sorted.filter((item) => item.topology !== 'association'),
  ]
})
watch(() => props.personSearch, () => { searchDismissed.value = false })

function locate(personId: string) {
  searchDismissed.value = true
  emit('locate', personId)
}

function locateFirstResult() {
  if (props.searchState === 'ready' && props.searchResults[0]) locate(props.searchResults[0].id)
}

function dismissOnFocusOut(event: FocusEvent) {
  if (!(event.currentTarget as HTMLElement).contains(event.relatedTarget as Node | null)) searchDismissed.value = true
}

function primaryName(person: Person) {
  return getPrimaryName(person)
}

function relationTypeOptionLabel(relationType: RelationType) {
  return relationType.topology === 'association'
    ? relationType.name
    : t('{0}（{1}）', [relationType.name, relationTopologyLabels[relationType.topology]])
}

function numberValue(event: Event, fallback: number) {
  const value = Number((event.target as HTMLInputElement).value)
  return Number.isFinite(value) ? Math.min(8, Math.max(0, Math.floor(value))) : fallback
}

function zoomPercent(value: number) {
  return Math.round((Number.isFinite(value) ? value : 1) * 100)
}

function commitZoom(event: Event, fallbackLevel: number) {
  const input = event.target as HTMLInputElement
  const requested = Number(input.value)
  if (!Number.isFinite(requested)) {
    input.value = String(zoomPercent(fallbackLevel))
    return
  }
  const percent = Math.min(250, Math.max(20, Math.round(requested)))
  input.value = String(percent)
  emit('zoomTo', percent / 100)
}

function selectTheme(theme: GraphThemeId) {
  emit('updateDisplayStyle', {
    theme,
    edgeRouting: activeDisplayStyle.value.edgeRouting,
  })
}

function selectEdgeRouting(edgeRouting: GraphEdgeRouting) {
  emit('updateDisplayStyle', {
    theme: activeDisplayStyle.value.theme,
    edgeRouting,
  })
}

function closePopover(popover: HTMLDetailsElement | undefined) {
  if (popover) popover.open = false
}

function dismissPopoverOnFocusOut(event: FocusEvent, popover: HTMLDetailsElement | undefined) {
  if (!popover) return
  if (!popover.contains(event.relatedTarget as Node | null)) popover.open = false
}
</script>

<template>
  <aside class="tree-toolbar" :aria-label="t('家谱树工具栏')">
    <div class="tree-toolbar__mode" :aria-label="t('家谱范围')">
      <button type="button" :class="{ active: mode === 'combined' }" @click="emit('updateMode', 'combined')">{{ t('综合') }}</button>
      <button type="button" :class="{ active: mode === 'ancestors' }" @click="emit('updateMode', 'ancestors')">{{ t('祖先') }}</button>
      <button type="button" :class="{ active: mode === 'descendants' }" @click="emit('updateMode', 'descendants')">{{ t('后代') }}</button>
      <label class="visually-hidden" for="tree-mode">{{ t('查看') }}</label>
      <select id="tree-mode" class="visually-hidden" name="treeMode" :value="mode" @change="emit('updateMode', ($event.target as HTMLSelectElement).value as TreeMode)">
        <option value="combined">{{ t('综合家庭') }}</option>
        <option value="ancestors">{{ t('祖先') }}</option>
        <option value="descendants">{{ t('后代') }}</option>
      </select>
    </div>

    <div class="tree-toolbar__layout" role="group" :aria-label="t('画布布局')">
      <button
        type="button"
        data-layout="tree"
        :class="{ active: canvasLayout === 'tree' }"
        :aria-pressed="canvasLayout === 'tree'"
        @click="emit('updateCanvasLayout', 'tree')"
      >{{ t('世系树') }}</button>
      <button
        type="button"
        data-layout="network"
        :class="{ active: canvasLayout === 'network' }"
        :aria-pressed="canvasLayout === 'network'"
        @click="emit('updateCanvasLayout', 'network')"
      >{{ t('关系网络') }}</button>
    </div>

    <div class="tree-toolbar__associations" role="group" :aria-label="t('关联关系图层')">
      <button
        type="button"
        name="toggleAssociations"
        :class="{ active: showAssociations }"
        :aria-pressed="showAssociations"
        :aria-label="showAssociations ? t('隐藏关联关系') : t('显示关联关系')"
        @click="emit('updateShowAssociations', !showAssociations)"
      >{{ t('关联关系') }}</button>
      <BaseSelectControl v-if="sortedRelationTypes.length" class="tree-toolbar__associations-select">
        <select
          name="associationTypeFilter"
          :aria-label="t('筛选关联类型')"
          :value="associationTypeFilter"
          @change="emit('updateAssociationTypeFilter', ($event.target as HTMLSelectElement).value)"
        >
          <option value="">{{ t('全部关联类型') }}</option>
          <option v-for="item in sortedRelationTypes" :key="item.id" :value="item.id">
            {{ relationTypeOptionLabel(item) }}
          </option>
        </select>
      </BaseSelectControl>
    </div>

    <div class="tree-toolbar__generation" :aria-label="t('显示代数')">
      <button type="button" :disabled="mode === 'descendants'" @click="emit('updateGenerationsUp', generationsUp === 8 ? 1 : generationsUp + 1)">{{ t('上 {0} 代', [generationsUp]) }}</button>
      <button type="button" :disabled="mode === 'ancestors'" @click="emit('updateGenerationsDown', generationsDown === 8 ? 1 : generationsDown + 1)">{{ t('下 {0} 代', [generationsDown]) }}</button>
      <label class="visually-hidden">{{ t('向上') }} <input name="generationsUp" type="number" min="0" max="8" :value="generationsUp" :disabled="mode === 'descendants'" @input="emit('updateGenerationsUp', numberValue($event, generationsUp))" />
      </label>
      <label class="visually-hidden">{{ t('向下') }} <input name="generationsDown" type="number" min="0" max="8" :value="generationsDown" :disabled="mode === 'ancestors'" @input="emit('updateGenerationsDown', numberValue($event, generationsDown))" />
      </label>
    </div>

    <div class="tree-toolbar__jump" @focusout="dismissOnFocusOut" @keydown.esc.stop="searchDismissed = true">
      <IconSearch :size="18" :stroke-width="1.7" aria-hidden="true" />
      <input
        type="search"
        :aria-label="t('搜索跳转人物')"
        :placeholder="t('搜索人物（姓名/字号）')"
        :value="personSearch"
        :aria-describedby="showSearchResults ? 'tree-search-feedback' : undefined"
        @focus="searchDismissed = false"
        @input="emit('updatePersonSearch', ($event.target as HTMLInputElement).value)"
        @keydown.enter.prevent="locateFirstResult"
        @keydown.down.prevent="resultList?.querySelector('button')?.focus()"
      />
      <label class="visually-hidden" for="tree-person-jump">{{ t('跳转人物') }}</label>
      <select id="tree-person-jump" class="visually-hidden" name="personJump" :value="centerPersonId" @change="emit('jump', ($event.target as HTMLSelectElement).value)">
        <option value="" disabled>{{ t('选择人物') }}</option>
        <option v-for="person in people" :key="person.id" :value="person.id">{{ primaryName(person) }}</option>
      </select>
      <div v-if="showSearchResults" class="tree-toolbar__search-results" role="region" :aria-label="t('人物搜索结果')">
        <p id="tree-search-feedback" role="status">
          <template v-if="searchState === 'loading' || searchState === 'idle'">{{ t('正在搜索人物…') }}</template>
          <template v-else-if="searchState === 'error'">{{ t('搜索失败：{0}', [searchError]) }}</template>
          <template v-else-if="!searchResults.length">{{ t('未找到匹配人物') }}</template>
          <template v-else>{{ t('找到 {0} 位人物，点击定位', [searchTotal]) }}<template v-if="searchTotal > searchResults.length">{{ t('；当前显示前 {0} 位，请缩小关键词', [searchResults.length]) }}</template>。</template>
        </p>
        <button v-if="searchState === 'error'" type="button" @click="emit('retrySearch')">{{ t('重新搜索') }}</button>
        <ul v-if="searchState === 'ready'" ref="resultList">
          <li v-for="person in searchResults" :key="person.id">
            <button type="button" :aria-label="t('定位{0}', [primaryName(person)])" @click="locate(person.id)">
              <strong>{{ primaryName(person) }}</strong>
              <span>{{ person.birth?.display ?? t('出生日期未记录') }}</span>
            </button>
          </li>
        </ul>
      </div>
    </div>

    <div class="tree-toolbar__zoom" :aria-label="t('缩放')">
      <button type="button" :aria-label="t('缩小')" @click="emit('zoomOut')"><IconMinus :size="18" aria-hidden="true" /></button>
      <label class="tree-toolbar__zoom-value">
        <input
          name="zoomPercent"
          type="number"
          min="20"
          max="250"
          step="1"
          inputmode="numeric"
          :aria-label="t('缩放百分比')"
          :value="zoomPercent(zoomLevel)"
          @change="commitZoom($event, zoomLevel)"
          @keydown.enter.prevent="commitZoom($event, zoomLevel)"
        />
        <span aria-hidden="true">%</span>
      </label>
      <button type="button" :aria-label="t('放大')" @click="emit('zoomIn')"><IconPlus :size="18" aria-hidden="true" /></button>
    </div>

    <details
      ref="stylePopover"
      class="tree-toolbar__style"
      @focusout="dismissPopoverOnFocusOut($event, stylePopover)"
      @keydown.esc.stop="closePopover(stylePopover)"
    >
      <summary :aria-label="t('画布与界面风格')">
        <IconPalette :size="16" :stroke-width="1.8" aria-hidden="true" />
        <span>{{ t('风格') }}</span>
        <span
          class="tree-toolbar__style-dot"
          :style="{ backgroundColor: activeTheme.swatches[1], borderColor: activeTheme.swatches[2] }"
          aria-hidden="true"
        />
      </summary>
      <div class="tree-toolbar__style-menu" role="region" :aria-label="t('画布与界面风格')">
        <div class="tree-toolbar__style-section">
          <strong class="tree-toolbar__style-heading">{{ t('换肤') }}</strong>
          <div class="tree-toolbar__theme-list" role="group" :aria-label="t('换肤')">
            <button
              v-for="themeId in GRAPH_THEME_IDS"
              :key="themeId"
              type="button"
              class="tree-toolbar__theme-option"
              :data-theme-option="themeId"
              :class="{ active: activeDisplayStyle.theme === themeId }"
              :aria-pressed="activeDisplayStyle.theme === themeId"
              @click="selectTheme(themeId)"
            >
              <span class="tree-toolbar__swatches" aria-hidden="true">
                <span
                  v-for="(swatch, index) in GRAPH_THEMES[themeId].swatches"
                  :key="index"
                  :style="{ backgroundColor: swatch }"
                />
              </span>
              <span class="tree-toolbar__theme-meta">
                <strong>{{ GRAPH_THEMES[themeId].label }}</strong>
                <small>{{ GRAPH_THEMES[themeId].description }}</small>
              </span>
              <IconCheck
                v-if="activeDisplayStyle.theme === themeId"
                class="tree-toolbar__theme-check"
                :size="15"
                :stroke-width="2.2"
                aria-hidden="true"
              />
            </button>
          </div>
        </div>
        <div class="tree-toolbar__style-section">
          <div class="tree-toolbar__routing-header">
            <strong class="tree-toolbar__style-heading">{{ t('连线风格') }}</strong>
            <span v-if="activeDisplayStyle.edgeRouting === 'auto'" class="tree-toolbar__routing-hint">
              {{ routingLabels[resolvedRouting]() }}
            </span>
          </div>
          <div class="tree-toolbar__routing-group" role="group" :aria-label="t('连线风格')">
            <button
              v-for="routing in GRAPH_EDGE_ROUTINGS"
              :key="routing"
              type="button"
              :data-routing-option="routing"
              :class="{ active: activeDisplayStyle.edgeRouting === routing }"
              :aria-pressed="activeDisplayStyle.edgeRouting === routing"
              @click="selectEdgeRouting(routing)"
            >{{ routingLabels[routing]() }}</button>
          </div>
        </div>
      </div>
    </details>

    <details
      ref="densityPopover"
      class="tree-toolbar__density"
      @focusout="dismissPopoverOnFocusOut($event, densityPopover)"
      @keydown.esc.stop="closePopover(densityPopover)"
    >
      <summary>{{ t('显示') }}</summary>
      <div class="tree-toolbar__density-menu">
        <label><input name="showAvatars" type="checkbox" :checked="density.avatars" @change="emit('updateDensity', { ...density, avatars: ($event.target as HTMLInputElement).checked })" />{{ t('头像') }}</label>
        <label><input name="showDates" type="checkbox" :checked="density.dates" @change="emit('updateDensity', { ...density, dates: ($event.target as HTMLInputElement).checked })" />{{ t('生卒日期') }}</label>
        <label><input name="showPlaces" type="checkbox" :checked="density.places" @change="emit('updateDensity', { ...density, places: ($event.target as HTMLInputElement).checked })" />{{ t('地点') }}</label>
        <label><input name="showRelationships" type="checkbox" :checked="density.relationships" @change="emit('updateDensity', { ...density, relationships: ($event.target as HTMLInputElement).checked })" />{{ t('关系说明') }}</label>
        <label><input name="showNames" type="checkbox" :checked="density.names" @change="emit('updateDensity', { ...density, names: ($event.target as HTMLInputElement).checked })" />{{ t('字、号等姓名') }}</label>
      </div>
    </details>

    <div class="tree-toolbar__actions">
      <BaseButton class="tree-toolbar__relayout" :name="t('重新布局')" size="sm" variant="secondary" @click="emit('relayout')"><IconRefresh :size="17" aria-hidden="true" />{{ t('重新布局') }}</BaseButton>
    </div>
    <button v-if="collapsedCount" class="tree-toolbar__collapsed" type="button" @click="emit('clearCollapsed')"> {{ t('已收起 {0} 个分支 · 全部展开', [collapsedCount]) }} </button>
  </aside>
</template>

<style scoped>
.tree-toolbar { display: flex; min-height: 4.65rem; flex-wrap: wrap; align-items: center; gap: .55rem; padding: .8rem 1.1rem; border-bottom: 1px solid var(--color-border); background: var(--color-card); color: var(--color-text); }
.tree-toolbar button, .tree-toolbar select { font: inherit; }
.tree-toolbar__mode, .tree-toolbar__layout, .tree-toolbar__associations, .tree-toolbar__generation, .tree-toolbar__zoom, .tree-toolbar__actions { display: flex; flex: 0 0 auto; align-items: center; }
.tree-toolbar__mode, .tree-toolbar__layout, .tree-toolbar__associations, .tree-toolbar__generation, .tree-toolbar__zoom { overflow: hidden; border: 1px solid var(--color-border); border-radius: .35rem; }
.tree-toolbar__mode button, .tree-toolbar__layout button, .tree-toolbar__associations button, .tree-toolbar__generation button, .tree-toolbar__zoom button { min-height: 2.35rem; padding: 0 .85rem; border: 0; border-right: 1px solid var(--color-border); background: var(--color-card); color: var(--color-text); cursor: pointer; font-size: .8rem; white-space: nowrap; transition: background-color 140ms ease, color 140ms ease; }
.tree-toolbar__mode button:hover:not(:disabled):not(.active), .tree-toolbar__layout button:hover:not(:disabled):not(.active), .tree-toolbar__associations button:hover:not(:disabled):not(.active), .tree-toolbar__generation button:hover:not(:disabled), .tree-toolbar__zoom button:hover:not(:disabled) { background: var(--color-muted-surface); }
.tree-toolbar__mode button:last-of-type, .tree-toolbar__layout button:last-of-type, .tree-toolbar__associations button:last-child, .tree-toolbar__generation button:last-of-type, .tree-toolbar__zoom button:last-child { border-right: 0; }
.tree-toolbar__mode button.active, .tree-toolbar__layout button.active, .tree-toolbar__associations button.active { background: var(--color-primary); color: var(--color-surface); font-weight: 600; }
.tree-toolbar__associations-select { max-width: 11.5rem; }
.tree-toolbar__associations-select :deep(select) { min-height: 2.35rem; padding: 0 2rem 0 .65rem; border: 0; border-radius: 0; background: var(--color-surface); color: var(--color-text); font-size: .78rem; }
.tree-toolbar__associations-select :deep(svg) { right: .45rem; }
.tree-toolbar__generation button:disabled { color: var(--color-muted); cursor: default; opacity: .6; }
.tree-toolbar__jump { position: relative; display: flex; min-width: 10rem; max-width: 18rem; flex: 1; align-items: center; gap: .45rem; padding: 0 .65rem; border: 1px solid var(--color-border); border-radius: .35rem; background: var(--color-surface); color: var(--color-muted); }
.tree-toolbar__jump:focus-within { outline: 2px solid var(--color-primary); outline-offset: 2px; }
.tree-toolbar__jump input { min-width: 5rem; min-height: 2.35rem; flex: 1; border: 0; outline: 0; background: transparent; color: var(--color-text); font-size: .78rem; }
.tree-toolbar__jump input::placeholder { color: var(--color-muted); }
.tree-toolbar__search-results { position: absolute; top: calc(100% + .4rem); right: 0; left: 0; z-index: 10; max-height: min(26rem, 55vh); overflow: auto; padding: .6rem; border: 1px solid var(--color-border); border-radius: var(--radius-sm); background: var(--color-card); color: var(--color-text); box-shadow: var(--shadow-md); }
.tree-toolbar__search-results p { margin: 0 0 .4rem; color: var(--color-muted); font-size: .75rem; }
.tree-toolbar__search-results ul { display: grid; gap: .3rem; margin: 0; padding: 0; list-style: none; }
.tree-toolbar__search-results button { display: grid; width: 100%; gap: .2rem; padding: .6rem; border: 0; border-radius: var(--radius-sm); background: var(--color-surface); color: var(--color-text); cursor: pointer; text-align: left; overflow-wrap: anywhere; }
.tree-toolbar__search-results button:hover { background: var(--color-muted-surface); }
.tree-toolbar__search-results span { color: var(--color-muted); font-size: .72rem; }
.tree-toolbar__zoom button { display: inline-flex; min-width: 2.8rem; align-items: center; justify-content: center; padding: 0; line-height: 1; }
.tree-toolbar__zoom button:last-child { border-left: 1px solid var(--color-border); }
.tree-toolbar__zoom-value { display: inline-flex; min-width: 3rem; min-height: 2.35rem; align-items: center; justify-content: center; box-sizing: border-box; background: var(--color-card); color: var(--color-text); line-height: 1; }
.tree-toolbar__zoom-value input { width: 2rem; padding: 0; border: 0; outline: 0; background: transparent; color: var(--color-text); font: inherit; font-size: .78rem; text-align: right; appearance: textfield; }
.tree-toolbar__zoom-value input::-webkit-inner-spin-button, .tree-toolbar__zoom-value input::-webkit-outer-spin-button { margin: 0; appearance: none; }
.tree-toolbar__zoom-value span { color: var(--color-muted); font-size: .78rem; line-height: 1; }
.tree-toolbar__style, .tree-toolbar__density { position: relative; display: block; height: calc(2.35rem + 2px); flex: 0 0 auto; }
.tree-toolbar__style summary, .tree-toolbar__density summary { display: inline-flex; box-sizing: border-box; height: calc(2.35rem + 2px); min-height: calc(2.35rem + 2px); align-items: center; gap: .4rem; padding: 0 .7rem; border: 1px solid var(--color-border); border-radius: .35rem; background: var(--color-surface); color: var(--color-text); cursor: pointer; font-size: .78rem; line-height: 1; list-style: none; white-space: nowrap; }
.tree-toolbar__style summary::-webkit-details-marker, .tree-toolbar__density summary::-webkit-details-marker { display: none; }
.tree-toolbar__style summary:hover, .tree-toolbar__density summary:hover { background: var(--color-muted-surface); }
.tree-toolbar__style[open], .tree-toolbar__density[open] { z-index: 6; }
.tree-toolbar__style[open] summary, .tree-toolbar__density[open] summary { border-color: var(--color-primary); background: var(--color-muted-surface); }
.tree-toolbar__style-dot { width: .6rem; height: .6rem; border: 1px solid; border-radius: 50%; flex: 0 0 auto; }
.tree-toolbar__style-menu { position: absolute; top: calc(100% + .35rem); right: 0; z-index: 2; display: grid; width: min(20rem, calc(100vw - 2rem)); gap: .8rem; padding: .85rem; border: 1px solid var(--color-border); border-radius: var(--radius-md); background: var(--color-card); color: var(--color-text); box-shadow: var(--shadow-md); }
.tree-toolbar__style-section { display: grid; gap: .45rem; }
.tree-toolbar__style-heading { color: var(--color-muted); font-size: .72rem; font-weight: 700; letter-spacing: .04em; }
.tree-toolbar__theme-list { display: grid; gap: .4rem; }
.tree-toolbar__theme-option { display: flex; width: 100%; align-items: center; gap: .6rem; padding: .52rem .6rem; border: 1px solid var(--color-border); border-radius: var(--radius-sm); background: var(--color-surface); color: var(--color-text); cursor: pointer; text-align: left; transition: border-color 140ms ease, background-color 140ms ease; }
.tree-toolbar__theme-option:hover { border-color: color-mix(in srgb, var(--color-primary) 50%, var(--color-border)); background: var(--color-muted-surface); }
.tree-toolbar__theme-option.active { border-color: var(--color-primary); background: color-mix(in srgb, var(--color-primary) 12%, var(--color-surface)); }
.tree-toolbar__swatches { display: inline-flex; flex: 0 0 auto; align-items: center; }
.tree-toolbar__swatches span { width: .85rem; height: .85rem; border: 1px solid color-mix(in srgb, var(--color-text) 18%, transparent); border-radius: 50%; }
.tree-toolbar__swatches span + span { margin-left: -.25rem; }
.tree-toolbar__theme-meta { display: grid; min-width: 0; flex: 1; gap: .1rem; }
.tree-toolbar__theme-meta strong { font-size: .8rem; font-weight: 650; line-height: 1.25; }
.tree-toolbar__theme-meta small { color: var(--color-muted); font-size: .7rem; line-height: 1.3; }
.tree-toolbar__theme-check { flex: 0 0 auto; color: var(--color-primary); }
.tree-toolbar__routing-header { display: flex; align-items: center; justify-content: space-between; gap: .5rem; }
.tree-toolbar__routing-hint { color: var(--color-muted); font-size: .7rem; }
.tree-toolbar__routing-group { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); overflow: hidden; border: 1px solid var(--color-border); border-radius: .35rem; }
.tree-toolbar__routing-group button { min-height: 2.15rem; padding: .25rem .4rem; border: 0; border-right: 1px solid var(--color-border); background: var(--color-surface); color: var(--color-text); cursor: pointer; font-size: .75rem; white-space: nowrap; }
.tree-toolbar__routing-group button:last-child { border-right: 0; }
.tree-toolbar__routing-group button:hover:not(.active) { background: var(--color-muted-surface); }
.tree-toolbar__routing-group button.active { background: var(--color-primary); color: var(--color-surface); font-weight: 600; }
.tree-toolbar__density-menu { position: absolute; top: calc(100% + .35rem); right: 0; z-index: 1; display: grid; min-width: 9.5rem; gap: var(--space-2); padding: var(--space-2); border: 1px solid var(--color-border); border-radius: var(--radius-sm); background: var(--color-card); color: var(--color-text); box-shadow: var(--shadow-md); }
.tree-toolbar__density label { display: flex; align-items: center; gap: var(--space-2); font-size: .8rem; line-height: 1.35; cursor: pointer; }
.tree-toolbar__actions { flex: 0 0 auto; gap: .45rem; margin-left: auto; }
.tree-toolbar__actions :deep(.base-button) { gap: .42rem; white-space: nowrap; }
.tree-toolbar__collapsed { border: 0; background: transparent; color: var(--color-accent); cursor: pointer; font-size: .75rem; text-decoration: underline; }
@media (max-width: 82rem) { .tree-toolbar__actions { display: none; } }
@media (max-width: 76rem) { .tree-toolbar { flex-wrap: wrap; } .tree-toolbar__jump { order: 4; flex-basis: 100%; max-width: none; } .tree-toolbar__actions { margin-left: auto; } }
</style>
