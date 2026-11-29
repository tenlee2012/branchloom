<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseDialog from '../../../design-system/BaseDialog.vue'
import BaseField from '../../../design-system/BaseField.vue'
import { useNotificationsStore } from '../../../app/stores/notifications'
import { useSessionStore } from '../../../app/stores/session'
import { localizeSystemMessage, t } from '../../../shared/i18n'
import { useBranchloomRepository } from '../../../shared/repository/injection'
import {
  dismissOpenArchive,
  importProjectArchive,
  importProjectArchiveAsCopy,
  listenOpenArchiveRequests,
  previewProjectArchive,
  requestNativeRepositoryRefresh,
  takePendingOpenArchives,
  type OpenArchiveRequest,
  type ProjectArchivePreview,
} from '../../../shared/repository/TauriRepository'

export interface OpenArchiveBridge {
  takePending: () => Promise<OpenArchiveRequest[]>
  listen: (onRequests: (requests: OpenArchiveRequest[]) => void) => Promise<() => void>
  preview: (path: string) => Promise<ProjectArchivePreview>
  importArchive: (path: string, overwrite: boolean) => Promise<string>
  importAsCopy: (path: string, newName?: string) => Promise<string>
  dismiss: (path: string) => Promise<void>
  refreshRepository: () => Promise<void>
}

const props = defineProps<{
  bridge?: OpenArchiveBridge
}>()

const repository = useBranchloomRepository()
const router = useRouter()
const session = useSessionStore()
const notifications = useNotificationsStore()

const activeBridge = computed<OpenArchiveBridge>(() => props.bridge ?? {
  takePending: takePendingOpenArchives,
  listen: listenOpenArchiveRequests,
  preview: previewProjectArchive,
  importArchive: importProjectArchive,
  importAsCopy: importProjectArchiveAsCopy,
  dismiss: dismissOpenArchive,
  refreshRepository: () => requestNativeRepositoryRefresh(repository),
})

type ConflictAction = 'copy' | 'overwrite' | 'open-existing'

const queue = ref<OpenArchiveRequest[]>([])
const loading = ref(false)
const submitting = ref(false)
const preview = ref<ProjectArchivePreview | null>(null)
const errorMessage = ref('')
const conflictAction = ref<ConflictAction>('copy')
const copyName = ref('')
const confirmOverwrite = ref(false)

let unlisten: (() => void) | null = null
let previewSequence = 0

const current = computed(() => queue.value[0] ?? null)
const isOpen = computed(() => current.value !== null)
const remainingCount = computed(() => Math.max(0, queue.value.length - 1))
const existingProject = computed(() => preview.value?.existingProject ?? null)

const canSubmit = computed(() => {
  if (loading.value || submitting.value || !preview.value) return false
  if (!existingProject.value) return true
  if (conflictAction.value === 'copy') return copyName.value.trim().length > 0
  if (conflictAction.value === 'overwrite') return confirmOverwrite.value
  return true
})

function enqueue(requests: OpenArchiveRequest[]) {
  if (!requests.length) return
  const existingPaths = new Set(queue.value.map((item) => item.path))
  const additions = requests.filter((item) => item.path && !existingPaths.has(item.path))
  if (additions.length) queue.value = [...queue.value, ...additions]
}

async function loadPreview(request: OpenArchiveRequest | null) {
  previewSequence += 1
  const sequence = previewSequence
  preview.value = null
  errorMessage.value = ''
  conflictAction.value = 'copy'
  confirmOverwrite.value = false
  copyName.value = ''
  if (!request) {
    loading.value = false
    return
  }
  loading.value = true
  try {
    const loaded = await activeBridge.value.preview(request.path)
    if (sequence !== previewSequence) return
    preview.value = loaded
    copyName.value = t('{0}（副本）', [loaded.projectName])
  } catch (error) {
    if (sequence !== previewSequence) return
    const raw = error instanceof Error ? error.message : String(error)
    errorMessage.value = localizeSystemMessage(raw).trim() || t('项目包暂时无法导入')
  } finally {
    if (sequence === previewSequence) loading.value = false
  }
}

watch(current, (next) => {
  void loadPreview(next)
}, { immediate: true })

async function closeCurrent() {
  if (submitting.value || !current.value) return
  const closing = current.value
  queue.value = queue.value.slice(1)
  try {
    await activeBridge.value.dismiss(closing.path)
  } catch {
    // Best-effort cleanup of mobile inbox copy; never block closing the dialog.
  }
}

async function submit() {
  if (!current.value || !preview.value || !canSubmit.value) return
  const request = current.value
  const currentPreview = preview.value

  if (existingProject.value && conflictAction.value === 'open-existing') {
    const targetId = existingProject.value.id
    submitting.value = true
    errorMessage.value = ''
    try {
      await activeBridge.value.dismiss(request.path).catch(() => {})
      const localProject = await repository.getProject(targetId)
      session.openProject(localProject, repository.getHistoryState())
      queue.value = queue.value.slice(1)
      await router.push({ name: 'project-tree', params: { projectId: targetId } })
    } catch (error) {
      const raw = error instanceof Error ? error.message : String(error)
      errorMessage.value = localizeSystemMessage(raw).trim() || t('项目包暂时无法导入')
    } finally {
      submitting.value = false
    }
    return
  }

  if (existingProject.value && conflictAction.value === 'copy' && !copyName.value.trim()) {
    errorMessage.value = t('请填写新项目名称。')
    return
  }

  submitting.value = true
  errorMessage.value = ''
  try {
    let importedProjectId: string
    const isCopy = Boolean(existingProject.value && conflictAction.value === 'copy')
    if (isCopy) {
      importedProjectId = await activeBridge.value.importAsCopy(request.path, copyName.value.trim())
    } else {
      const overwrite = Boolean(existingProject.value && conflictAction.value === 'overwrite')
      importedProjectId = await activeBridge.value.importArchive(request.path, overwrite)
    }
    await activeBridge.value.refreshRepository()
    const importedProject = await repository.getProject(importedProjectId)
    session.openProject(importedProject, repository.getHistoryState())
    session.saveStatus = 'saved'
    queue.value = queue.value.slice(1)
    await router.push({ name: 'project-overview', params: { projectId: importedProjectId } })
    notifications.push(
      isCopy
        ? t('已另存为新项目：{0}', [importedProject.name])
        : t('项目包导入成功：{0}', [importedProject.name]),
      'success',
    )
    if (currentPreview.projectId === importedProjectId && !isCopy) {
      session.saveError = undefined
    }
  } catch (error) {
    const raw = error instanceof Error ? error.message : String(error)
    errorMessage.value = localizeSystemMessage(raw).trim() || t('项目包暂时无法导入')
  } finally {
    submitting.value = false
  }
}

onMounted(async () => {
  try {
    unlisten = await activeBridge.value.listen((requests) => {
      enqueue(requests)
    })
    const pending = await activeBridge.value.takePending()
    enqueue(pending)
  } catch {
    // Non-Tauri web runtime does not expose native open-archive queue.
  }
})

onBeforeUnmount(() => {
  unlisten?.()
  unlisten = null
})
</script>

<template>
  <BaseDialog
    :open="isOpen"
    :title="t('打开项目包')"
    :description="t('该项目包将导入到本地托管库，不会直接修改原文件。')"
    :show-close="!submitting"
    @close="closeCurrent"
  >
    <div v-if="current" class="open-archive-dialog" :aria-busy="loading || submitting">
      <div class="open-archive-dialog__meta">
        <span class="open-archive-dialog__label">{{ t('项目包文件') }}</span>
        <strong class="open-archive-dialog__filename">{{ current.displayName }}</strong>
      </div>

      <p v-if="loading" class="open-archive-dialog__status" role="status">
        {{ t('正在读取并校验项目包…') }}
      </p>

      <div v-else-if="preview" class="open-archive-dialog__content">
        <dl class="open-archive-dialog__summary">
          <div>
            <dt>{{ t('项目名称') }}</dt>
            <dd>{{ preview.projectName }}</dd>
          </div>
          <div>
            <dt>{{ t('格式版本') }}</dt>
            <dd>v{{ preview.formatVersion }}</dd>
          </div>
          <div class="open-archive-dialog__summary-wide">
            <dt>{{ t('包含资料') }}</dt>
            <dd>
              {{
                t('人物 {0} · 关系 {1} · 关系类型 {2} · 事件 {3} · 附件 {4}', [
                  preview.people,
                  preview.relationships,
                  preview.relationTypes,
                  preview.events,
                  preview.attachments,
                ])
              }}
            </dd>
          </div>
        </dl>

        <section v-if="existingProject" class="open-archive-dialog__conflict" aria-live="polite">
          <p class="open-archive-dialog__conflict-title">
            {{ t('本地已存在同标识项目“{0}”', [existingProject.name]) }}
          </p>
          <p class="open-archive-dialog__conflict-meta">
            {{ t('最近更新：{0}', [existingProject.updatedAt]) }}
          </p>

          <fieldset class="open-archive-dialog__choices">
            <legend>{{ t('请选择处理方式') }}</legend>

            <label class="open-archive-dialog__choice">
              <input v-model="conflictAction" type="radio" name="blpConflictAction" value="copy" />
              <span>
                <strong>{{ t('另存为新项目（推荐）') }}</strong>
                <small>{{ t('重新分配新的项目与实体编号，完整保留本地现有项目不被改动。') }}</small>
              </span>
            </label>

            <div v-if="conflictAction === 'copy'" class="open-archive-dialog__copy-field">
              <BaseField id="open-archive-copy-name" :label="t('新项目名称')">
                <input
                  id="open-archive-copy-name"
                  v-model="copyName"
                  type="text"
                  name="copyProjectName"
                  :disabled="submitting"
                  maxlength="120"
                />
              </BaseField>
            </div>

            <label class="open-archive-dialog__choice">
              <input v-model="conflictAction" type="radio" name="blpConflictAction" value="overwrite" />
              <span>
                <strong>{{ t('覆盖本地现有项目') }}</strong>
                <small>{{ t('替换本地项目内容，原有本地快照与历史记录仍会保留。') }}</small>
              </span>
            </label>

            <label v-if="conflictAction === 'overwrite'" class="open-archive-dialog__confirm">
              <input v-model="confirmOverwrite" type="checkbox" name="confirmOverwrite" :disabled="submitting" />
              <span>{{ t('我确认覆盖本地现有项目“{0}”', [existingProject.name]) }}</span>
            </label>

            <label class="open-archive-dialog__choice">
              <input v-model="conflictAction" type="radio" name="blpConflictAction" value="open-existing" />
              <span>
                <strong>{{ t('打开本地现有项目') }}</strong>
                <small>{{ t('不导入此文件，直接切换到本地现有项目。') }}</small>
              </span>
            </label>
          </fieldset>
        </section>
      </div>

      <p v-if="errorMessage" class="open-archive-dialog__error" role="alert">
        {{ errorMessage }}
      </p>

      <p v-if="remainingCount > 0" class="open-archive-dialog__queue-note">
        {{ t('还有 {0} 个待打开的项目包', [remainingCount]) }}
      </p>

      <footer class="open-archive-dialog__actions">
        <BaseButton variant="secondary" :disabled="submitting" @click="closeCurrent">
          {{ preview ? t('取消') : t('关闭') }}
        </BaseButton>
        <BaseButton
          v-if="preview"
          :variant="existingProject && conflictAction === 'overwrite' ? 'danger' : 'primary'"
          :disabled="!canSubmit"
          @click="submit"
        >
          <template v-if="submitting">{{ t('正在导入项目包…') }}</template>
          <template v-else-if="!existingProject">{{ t('导入并打开') }}</template>
          <template v-else-if="conflictAction === 'copy'">{{ t('另存为新项目并打开') }}</template>
          <template v-else-if="conflictAction === 'overwrite'">{{ t('覆盖导入并打开') }}</template>
          <template v-else>{{ t('打开本地现有项目') }}</template>
        </BaseButton>
      </footer>
    </div>
  </BaseDialog>
</template>

<style scoped>
.open-archive-dialog {
  display: grid;
  gap: var(--space-4);
}

.open-archive-dialog__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-3) var(--space-4);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md);
  background: var(--color-muted-surface);
}

.open-archive-dialog__label {
  color: var(--color-muted);
  font-size: 0.875rem;
}

.open-archive-dialog__filename {
  word-break: break-all;
}

.open-archive-dialog__status {
  margin: 0;
  color: var(--color-muted);
}

.open-archive-dialog__content {
  display: grid;
  gap: var(--space-4);
}

.open-archive-dialog__summary {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-3);
  margin: 0;
}

.open-archive-dialog__summary-wide {
  grid-column: 1 / -1;
}

.open-archive-dialog__summary dt {
  color: var(--color-muted);
  font-size: 0.8125rem;
}

.open-archive-dialog__summary dd {
  margin: var(--space-1) 0 0;
  font-weight: 500;
}

.open-archive-dialog__conflict {
  display: grid;
  gap: var(--space-3);
  padding: var(--space-4);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md);
  background: var(--color-muted-surface);
}

.open-archive-dialog__conflict-title {
  margin: 0;
  font-weight: 600;
}

.open-archive-dialog__conflict-meta {
  margin: 0;
  color: var(--color-muted);
  font-size: 0.875rem;
}

.open-archive-dialog__choices {
  display: grid;
  gap: var(--space-2);
  margin: 0;
  padding: 0;
  border: 0;
}

.open-archive-dialog__choices legend {
  margin-bottom: var(--space-2);
  font-size: 0.875rem;
  font-weight: 600;
}

.open-archive-dialog__choice {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-surface);
  cursor: pointer;
}

.open-archive-dialog__choice span {
  display: grid;
  gap: 2px;
}

.open-archive-dialog__choice small {
  color: var(--color-muted);
}

.open-archive-dialog__copy-field {
  padding: 0 var(--space-2) var(--space-2);
}

.open-archive-dialog__confirm {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-sm);
  color: var(--color-danger);
  font-size: 0.875rem;
  font-weight: 500;
  cursor: pointer;
}

.open-archive-dialog__error {
  margin: 0;
  padding: var(--space-3) var(--space-4);
  border: 1px solid var(--color-danger);
  border-radius: var(--radius-sm);
  color: var(--color-danger);
  font-size: 0.875rem;
}

.open-archive-dialog__queue-note {
  margin: 0;
  color: var(--color-muted);
  font-size: 0.8125rem;
}

.open-archive-dialog__actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--space-2);
}

@media (max-width: 520px) {
  .open-archive-dialog__summary {
    grid-template-columns: 1fr;
  }

  .open-archive-dialog__actions {
    flex-direction: column-reverse;
  }
}
</style>
