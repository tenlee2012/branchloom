<script setup lang="ts">
import LanguageSelect from './LanguageSelect.vue'
import { getLocale, localizeSystemMessage, t } from '../../shared/i18n'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { storeToRefs } from 'pinia'
import { RouterLink, useRoute } from 'vue-router'
import {
  IconChevronDown,
  IconClock,
  IconBrandGithub,
  IconFolder,
  IconHistory,
  IconNetwork,
  IconPlus,
  IconRefresh,
  IconRotateClockwise,
  IconRobot,
  IconSettings,
  IconShieldCheck,
  IconUser,
  IconUsersGroup,
  IconFileDescription,
} from '@tabler/icons-vue'
import BaseButton from '../../design-system/BaseButton.vue'
import type { Project } from '../../shared/domain/types'
import { useBranchloomRepository } from '../../shared/repository/injection'
import {
  NATIVE_STATE_REFRESHED_EVENT,
  PROJECT_DATA_CHANGED_EVENT,
} from '../../shared/repository/TauriRepository'
import { useSessionStore } from '../stores/session'
import { loadRuntimeCapabilities } from '../../shared/runtimeCapabilities'
import appIcon from '../../../src-tauri/icons/icon.png'

const props = defineProps<{ projectId: string; projectName: string; mobile?: boolean }>()
const route = useRoute()
const repository = useBranchloomRepository()
const session = useSessionStore()
const { canUndo, canRedo, saveStatus } = storeToRefs(session)
const projectSwitcher = ref<HTMLDetailsElement>()
const projects = ref<Project[]>([])
const projectListError = ref('')
const issueCount = ref<number>()
const aiToolsAvailable = ref(false)
const projectTreePath = computed(() => props.projectId
  ? `/project/${encodeURIComponent(props.projectId)}/tree`
  : '/')
const aiToolsTarget = computed(() => props.projectId
  ? { name: 'project-ai-tools', params: { projectId: props.projectId } }
  : { name: 'ai-tools' })
const isAiToolsCurrent = computed(() => ['ai-tools', 'project-ai-tools'].includes(String(route.name)))
let issueRequestId = 0

async function loadProjects() {
  projectListError.value = ''
  try {
    projects.value = await repository.listProjects()
  } catch (error) {
    projectListError.value = error instanceof Error && localizeSystemMessage(error.message).trim()
      ? localizeSystemMessage(error.message)
      : t('项目列表暂时无法读取')
  }
}

function closeProjectSwitcher() {
  projectSwitcher.value?.removeAttribute('open')
}

async function loadIssueCount(scopedProjectId = props.projectId) {
  const request = ++issueRequestId
  issueCount.value = undefined
  try {
    const issues = await repository.inspectProject(scopedProjectId)
    if (request !== issueRequestId || scopedProjectId !== props.projectId) return
    issueCount.value = issues.length
  } catch {
    if (request !== issueRequestId || scopedProjectId !== props.projectId) return
    issueCount.value = undefined
  }
}

watch(() => props.projectId, (projectId) => {
  if (!projectId) {
    projects.value = []
    projectListError.value = ''
    issueCount.value = undefined
    return
  }
  void loadProjects()
  void loadIssueCount(projectId)
}, { immediate: true })

watch(saveStatus, (status) => {
  if (status === 'saved') void loadIssueCount()
})

function refreshIssueCount() {
  void loadIssueCount()
}

onMounted(() => {
  void loadRuntimeCapabilities().then(({ aiTools }) => { aiToolsAvailable.value = aiTools }).catch(() => {})
  window.addEventListener(PROJECT_DATA_CHANGED_EVENT, refreshIssueCount)
  window.addEventListener(NATIVE_STATE_REFRESHED_EVENT, refreshIssueCount)
})

onBeforeUnmount(() => {
  window.removeEventListener(PROJECT_DATA_CHANGED_EVENT, refreshIssueCount)
  window.removeEventListener(NATIVE_STATE_REFRESHED_EVENT, refreshIssueCount)
})

const navigation = computed(() => {
  if (!props.projectId) return []
  const base = `/project/${props.projectId}`
  return [
    { label: t('家谱树'), icon: IconNetwork, to: `${base}/tree`, segment: '/tree' },
    { label: t('人物'), icon: IconUser, to: `${base}/people`, segment: '/people' },
    { label: t('查称呼'), icon: IconUsersGroup, to: `${base}/kinship`, segment: '/kinship' },
    { label: t('时间线'), icon: IconClock, to: `${base}/timeline`, segment: '/timeline' },
    { label: t('资料来源'), icon: IconFileDescription, to: `${base}/sources`, segment: '/sources' },
  ]
})

const projectNavigation = computed(() => {
  if (!props.projectId) return []
  const base = `/project/${props.projectId}`
  return [
    {
      label: t('项目管理'),
      icon: IconFolder,
      to: `${base}/manage/overview`,
      segment: '/manage/',
      badge: undefined,
    },
    {
      label: t('协作同步'),
      icon: IconRefresh,
      to: `${base}/collaboration-sync`,
      segment: '/collaboration-sync',
      badge: undefined,
    },
    {
      label: t('数据检查'),
      icon: IconShieldCheck,
      to: `${base}/manage/checks`,
      segment: '/manage/checks',
      badge: issueCount.value,
    },
  ]
})

function isCurrent(segment: string) {
  return route.path.startsWith(`/project/${props.projectId}${segment}`)
}

function isExact(to: string) {
  return route.path === to
}
</script>

<template>
  <aside class="app-sidebar" :class="{ 'app-sidebar--mobile': mobile }" data-tauri-drag-region>
    <RouterLink
      class="app-sidebar__brand"
      :to="projectTreePath"
      :aria-label="projectId ? t('返回当前项目家谱树') : t('返回 Branchloom 首页')"
      :title="projectId ? t('返回当前项目家谱树') : t('返回 Branchloom 首页')"
    >
      <img class="app-sidebar__seal" :src="appIcon" alt="" aria-hidden="true" />
      <span>
        <strong>{{ t('有谱') }}</strong>
        <small>{{ getLocale() === 'en' ? 'FAMILY ARCHIVE' : 'BRANCHLOOM' }}</small>
      </span>
    </RouterLink>

    <div v-if="projectId" class="app-sidebar__project">
      <span>{{ t('当前项目') }}</span>
      <details ref="projectSwitcher" class="app-sidebar__project-switcher">
        <summary :aria-label="t('切换项目')" tabindex="0">
          <strong :title="projectName">{{ projectName }}</strong>
          <IconChevronDown :size="16" aria-hidden="true" />
        </summary>
        <div class="app-sidebar__project-panel">
          <nav :aria-label="t('项目列表')">
            <RouterLink
              v-for="project in projects"
              :key="project.id"
              :to="{ name: 'project-tree', params: { projectId: project.id } }"
              :aria-current="project.id === projectId ? 'page' : undefined"
              @click="closeProjectSwitcher"
            >
              <span>{{ project.name }}</span>
              <small v-if="project.id === projectId">{{ t('当前') }}</small>
            </RouterLink>
            <small v-if="projectListError" class="app-sidebar__project-error" role="alert">
              {{ projectListError }}
            </small>
          </nav>
          <RouterLink
            class="app-sidebar__new-project"
            :to="{ name: 'project-new', params: { projectId } }"
            :aria-label="t('新建项目')"
            @click="closeProjectSwitcher"
          >
            <IconPlus :size="17" aria-hidden="true" />{{ t('新建项目') }} </RouterLink>
          <RouterLink
            class="app-sidebar__new-project app-sidebar__github-import"
            :to="{ name: 'github-import' }"
            :aria-label="t('从 GitHub 导入项目')"
            @click="closeProjectSwitcher"
          >
            <IconBrandGithub :size="17" aria-hidden="true" />{{ t('从 GitHub 导入') }} </RouterLink>
          <div class="app-sidebar__history" :aria-label="t('编辑历史')">
            <BaseButton
              variant="ghost"
              size="sm"
              :disabled="!canUndo || saveStatus === 'saving'"
              :aria-label="t('撤销最近修改')"
              @click="session.undo(repository)"
            >
              <IconHistory :size="16" aria-hidden="true" />{{ t('撤销') }} </BaseButton>
            <BaseButton
              variant="ghost"
              size="sm"
              :disabled="!canRedo || saveStatus === 'saving'"
              :aria-label="t('重做最近修改')"
              @click="session.redo(repository)"
            >
              <IconRotateClockwise :size="16" aria-hidden="true" />{{ t('重做') }} </BaseButton>
          </div>
        </div>
      </details>
    </div>
    <div v-else class="app-sidebar__project app-sidebar__project--empty">
      <span>{{ t('当前项目') }}</span>
      <RouterLink to="/">{{ t('尚未打开项目') }}</RouterLink>
    </div>

    <nav class="app-sidebar__navigation" :aria-label="t('项目导航')">
      <RouterLink
        v-for="item in navigation"
        :key="item.label"
        :to="item.to"
        :aria-label="item.label"
        :aria-current="isExact(item.to) ? 'page' : undefined"
        :class="[
          'app-sidebar__link',
          { 'app-sidebar__link--active': isCurrent(item.segment) },
        ]"
      >
        <component :is="item.icon" class="app-sidebar__glyph" :size="24" :stroke-width="1.6" aria-hidden="true" />
        <span class="app-sidebar__link-label">{{ item.label }}</span>
      </RouterLink>
    </nav>

    <nav class="app-sidebar__navigation app-sidebar__navigation--project" :aria-label="t('项目管理导航')">
      <RouterLink
        v-for="item in projectNavigation"
        :key="item.label"
        :to="item.to"
        :aria-label="item.label"
        :aria-current="isExact(item.to) ? 'page' : undefined"
        :class="['app-sidebar__link', { 'app-sidebar__link--active': isCurrent(item.segment) }]"
      >
        <component :is="item.icon" class="app-sidebar__glyph" :size="24" :stroke-width="1.6" aria-hidden="true" />
        <span class="app-sidebar__link-copy">
          <span class="app-sidebar__link-label">{{ item.label }}</span>
        </span>
        <span
          v-if="item.badge"
          class="app-sidebar__badge"
          :aria-label="t('{0} 个问题', [item.badge])"
        >{{ item.badge }}</span>
      </RouterLink>
    </nav>

    <div class="app-sidebar__footer">
      <div v-if="mobile" class="app-sidebar__language">
        <span>{{ t('界面语言') }}</span>
        <LanguageSelect />
      </div>
      <RouterLink
        v-if="aiToolsAvailable"
        :to="aiToolsTarget"
        :aria-current="isAiToolsCurrent ? 'page' : undefined"
      ><IconRobot :size="22" aria-hidden="true" />{{ t('AI 工具') }}</RouterLink>
      <RouterLink v-if="projectId" :to="`/project/${projectId}/manage/settings`"><IconSettings :size="22" aria-hidden="true" />{{ t('设置') }}</RouterLink>
    </div>
  </aside>
</template>

<style scoped>
.app-sidebar {
  display: flex;
  min-width: 0;
  flex-direction: column;
  border-right: 1px solid var(--color-sidebar-border);
  background: var(--color-sidebar-bg);
  color: var(--color-sidebar-text);
}

.app-sidebar__brand {
  display: flex;
  align-items: center;
  flex-direction: column;
  gap: .55rem;
  padding: 2.8rem 1rem .9rem;
  color: var(--color-sidebar-text);
  text-align: center;
  text-decoration: none;
}

.app-sidebar__seal {
  width: 4.5rem;
  height: 4.5rem;
  border: 1px solid var(--color-sidebar-seal-border);
  border-radius: 50%;
  object-fit: cover;
}

.app-sidebar__brand strong,
.app-sidebar__brand small {
  display: block;
}

.app-sidebar__brand strong {
  font-family: var(--font-heading);
  font-size: 1.75rem;
  font-weight: 520;
  letter-spacing: .18em;
}

.app-sidebar__brand strong:lang(en) {
  font-size: 1.45rem;
  letter-spacing: 0;
  white-space: nowrap;
}

.app-sidebar__brand small {
  margin-top: .2rem;
  color: var(--color-sidebar-muted);
  font-size: .66rem;
  letter-spacing: .2em;
}

.app-sidebar__project {
  display: grid;
  gap: .55rem;
  margin: 0 1.1rem 1rem;
  padding: 1rem .35rem;
  border-bottom: 1px solid var(--color-sidebar-divider);
}

.app-sidebar__project span {
  color: var(--color-sidebar-muted);
  font-size: .72rem;
  letter-spacing: .08em;
}

.app-sidebar__project--empty a {
  color: var(--color-sidebar-text);
  font-family: var(--font-heading);
  font-size: .95rem;
  text-decoration: none;
}

.app-sidebar__project-switcher {
  position: relative;
  min-width: 0;
}

.app-sidebar__project-switcher summary {
  display: flex;
  min-width: 0;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  cursor: pointer;
  list-style: none;
}

.app-sidebar__project-switcher summary::-webkit-details-marker {
  display: none;
}

.app-sidebar__project-switcher strong {
  overflow: hidden;
  font-family: var(--font-heading);
  font-size: 1.08rem;
  font-weight: 520;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.app-sidebar__project-panel {
  position: absolute;
  z-index: 30;
  top: calc(100% + .6rem);
  left: -.35rem;
  display: grid;
  width: 17rem;
  overflow: hidden;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-surface);
  box-shadow: var(--shadow-md);
  color: var(--color-text);
}

.app-sidebar__project-panel nav {
  display: grid;
  gap: .15rem;
  padding: .5rem;
}

.app-sidebar__project-panel nav a {
  display: flex;
  justify-content: space-between;
  gap: var(--space-2);
  padding: .55rem;
  border-radius: var(--radius-sm);
  color: var(--color-text);
  font-size: .8rem;
  text-decoration: none;
}

.app-sidebar__project-panel nav a:hover,
.app-sidebar__project-panel nav a[aria-current='page'] {
  background: var(--color-muted-surface);
}

.app-sidebar__project-panel nav a span {
  overflow: hidden;
  color: inherit;
  font-size: inherit;
  letter-spacing: 0;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.app-sidebar__project-panel nav a small {
  color: var(--color-primary);
}

.app-sidebar__project-error {
  padding: .4rem .55rem;
  color: var(--color-danger);
}

.app-sidebar__new-project {
  display: flex;
  align-items: center;
  gap: .4rem;
  padding: .7rem 1rem;
  border-top: 1px solid var(--color-border);
  color: var(--color-primary);
  font-size: .8rem;
  font-weight: 700;
  text-decoration: none;
}

.app-sidebar__github-import {
  border-top: 0;
  padding-top: .2rem;
}

.app-sidebar__history {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: .2rem;
  padding: .4rem;
  border-top: 1px solid var(--color-border);
}

.app-sidebar__navigation {
  display: grid;
  min-width: 0;
  gap: .38rem;
  padding: 0 .75rem;
}

.app-sidebar__link {
  display: flex;
  min-height: 3rem;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-2) var(--space-3);
  border-radius: .5rem;
  color: var(--color-sidebar-text-soft);
  font-size: .96rem;
  font-weight: 560;
  text-decoration: none;
}

.app-sidebar__link:hover {
  background: var(--color-sidebar-hover);
  color: var(--color-sidebar-active-text);
}

.app-sidebar__link--active,
.app-sidebar__link[aria-current='page'] {
  background: var(--color-sidebar-active);
  box-shadow: inset 0 0 0 1px var(--color-sidebar-active-border);
  color: var(--color-sidebar-active-text);
}

.app-sidebar__glyph {
  flex: 0 0 auto;
  opacity: .9;
}

.app-sidebar__link-copy {
  display: grid;
  min-width: 0;
  gap: .12rem;
}

.app-sidebar__navigation--project {
  margin-top: auto;
  padding-top: 1.1rem;
  border-top: 1px solid var(--color-sidebar-divider);
}

.app-sidebar__badge {
  display: grid;
  width: 1.35rem;
  height: 1.35rem;
  margin-left: auto;
  place-items: center;
  border-radius: 50%;
  background: var(--color-accent);
  color: var(--color-accent-text);
  font-size: .7rem;
}

.app-sidebar__footer {
  display: grid;
  gap: .8rem;
  margin: 1rem 1.1rem 1.35rem;
  padding-top: 1rem;
  border-top: 1px solid var(--color-sidebar-divider);
  color: var(--color-sidebar-text-soft);
  font-size: .78rem;
}

.app-sidebar__footer a {
  display: flex;
  align-items: center;
  gap: .7rem;
  color: inherit;
  text-decoration: none;
}

.app-sidebar__language { display: grid; gap: .35rem; }
.app-sidebar__language :deep(.language-select) { color: inherit; }

.app-sidebar__footer a[aria-current='page'] {
  color: var(--color-sidebar-active-text);
  font-weight: 700;
}

@media (max-width: 64rem) {
  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__brand span:not(.app-sidebar__seal),
  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__project,
  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__link-label,
  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__link-copy,
  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__footer {
    display: none;
  }

  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__brand,
  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__link {
    min-width: 0;
    justify-content: center;
    gap: 0;
    padding-inline: var(--space-2);
  }

  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__link {
    width: 100%;
  }

  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__seal {
    width: 2.5rem;
    height: 2.5rem;
  }

  .app-sidebar:not(.app-sidebar--mobile) .app-sidebar__badge {
    display: none;
  }
}

.app-sidebar--mobile .app-sidebar__brand { flex-direction: row; justify-content: flex-start; gap: .8rem; padding: 1.15rem 3.5rem 1.15rem 1.25rem; text-align: left; }
.app-sidebar--mobile .app-sidebar__seal { width: 2.75rem; height: 2.75rem; }
.app-sidebar--mobile .app-sidebar__brand strong { font-size: 1.5rem; }
.app-sidebar--mobile .app-sidebar__project { margin-inline: 1rem; padding: .75rem .25rem; }
.app-sidebar--mobile .app-sidebar__project-switcher summary { min-height: 2.75rem; }
.app-sidebar--mobile .app-sidebar__project-panel { position: static; width: 100%; margin-top: .6rem; }
.app-sidebar--mobile .app-sidebar__project-panel a { min-height: 2.75rem; align-items: center; }
.app-sidebar--mobile .app-sidebar__navigation--project { margin-top: 1rem; }
.app-sidebar--mobile .app-sidebar__footer { gap: .25rem; margin-top: auto; }
.app-sidebar--mobile .app-sidebar__footer a { min-height: 2.75rem; }
</style>
