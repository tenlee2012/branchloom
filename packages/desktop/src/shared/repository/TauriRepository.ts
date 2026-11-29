import { t } from '../i18n'
import { isTauri } from '@tauri-apps/api/core'
import type { PublicationRequest, PublicationStatus } from '../domain/publication'
import type {
  BranchloomRepository,
  DuplicateCandidate,
  PersonMergeInput,
  PersonMergeResult,
  RelationType,
  RelationTypePresetImportResult,
  RelationTypeUsage,
  Relationship,
  Snapshot,
} from '../domain/types'
import { BrowserPrototypeRepository } from './BrowserPrototypeRepository'
import {
  PROTOTYPE_STORAGE_KEY,
  RepositoryError,
  SNAPSHOT_PAYLOADS_STORAGE_KEY,
  parseSnapshotPayloads,
  type PrototypeStorage,
} from './storage'

export interface NormalizedStatePayload {
  stateJson: string
  snapshotPayloadsJson: string
}

export interface NativeStateSnapshot {
  revision: number
  state: NormalizedStatePayload | null
}

export interface NativeStateGateway {
  publication?<T>(input: PublicationRequest): Promise<T>
  revision(): Promise<number>
  load(): Promise<NativeStateSnapshot>
  save(state: NormalizedStatePayload, expectedRevision: number): Promise<number>
  createManualSnapshot?(projectId: string, note: string): Promise<NativeManualSnapshotResult>
  listDuplicateCandidates?(projectId: string): Promise<DuplicateCandidate[]>
  listRelationTypes?(projectId: string): Promise<RelationType[]>
  saveRelationType?(relationType: RelationType, expectedRevision?: number): Promise<RelationType>
  deleteRelationType?(projectId: string, relationTypeId: string): Promise<void>
  getRelationTypeUsage?(projectId: string, relationTypeId: string): Promise<RelationTypeUsage>
  importRelationTypePreset?(projectId: string, presetKey: string): Promise<RelationTypePresetImportResult>
  applyMutation?(
    method: string,
    args: unknown[],
    expectedRevision: number,
  ): Promise<NativeMutationResult>
}

export interface NativeMutationResult {
  result: unknown
  revision: number
}

export interface NativeManualSnapshotResult {
  snapshot: Snapshot
  revision: number
}

export const NATIVE_STATE_REFRESHED_EVENT = 'branchloom:native-state-refreshed'
export const PROJECT_DATA_CHANGED_EVENT = 'branchloom:project-data-changed'
const refreshNativeStateSymbol = Symbol('refreshNativeState')

function notifyProjectDataChanged() {
  window.dispatchEvent(new Event(PROJECT_DATA_CHANGED_EVENT))
}

type RefreshableRepository = BranchloomRepository & {
  [refreshNativeStateSymbol]?: (force?: boolean) => Promise<boolean>
}

export async function refreshNativeRepository(
  repository: BranchloomRepository,
  force = false,
): Promise<boolean> {
  const refresh = (repository as RefreshableRepository)[refreshNativeStateSymbol]
  if (!refresh) return false
  return refresh(force)
}

export function usesManagedLocalStorage(repository: BranchloomRepository): boolean {
  return Boolean((repository as RefreshableRepository)[refreshNativeStateSymbol])
}

export function supportsProjectArchives(): boolean {
  return isTauri()
}

export async function exportProjectArchive(projectId: string, path: string): Promise<void> {
  const { invoke } = await import('@tauri-apps/api/core')
  await invoke('export_project_archive', {
    input: { projectId, path, overwrite: false },
  })
}

export interface OpenArchiveRequest {
  path: string
  displayName: string
  staged: boolean
}

export interface ExistingProjectSummary {
  id: string
  name: string
  updatedAt: string
}

export interface ProjectArchivePreview {
  projectId: string
  projectName: string
  formatVersion: string
  people: number
  relationships: number
  relationTypes: number
  events: number
  attachments: number
  existingProject?: ExistingProjectSummary | null
}

export async function takePendingOpenArchives(): Promise<OpenArchiveRequest[]> {
  if (!isTauri()) return []
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke<OpenArchiveRequest[]>('take_pending_open_archives')
}

export async function dismissOpenArchive(path: string): Promise<void> {
  if (!isTauri()) return
  const { invoke } = await import('@tauri-apps/api/core')
  await invoke('dismiss_open_archive', { input: { path } })
}

export async function previewProjectArchive(path: string): Promise<ProjectArchivePreview> {
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke<ProjectArchivePreview>('preview_project_archive', {
    input: { path },
  })
}

export async function importProjectArchive(path: string, overwrite = false): Promise<string> {
  const { invoke } = await import('@tauri-apps/api/core')
  const result = await invoke<{ projectId: string }>('import_project_archive', {
    input: { projectId: '', path, overwrite },
  })
  return result.projectId
}

export async function importProjectArchiveAsCopy(path: string, newName?: string): Promise<string> {
  const { invoke } = await import('@tauri-apps/api/core')
  const result = await invoke<{ projectId: string }>('import_project_archive_as_copy', {
    input: newName && newName.trim() ? { path, newName: newName.trim() } : { path },
  })
  return result.projectId
}

export async function listenOpenArchiveRequests(
  onRequests: (requests: OpenArchiveRequest[]) => void,
): Promise<() => void> {
  if (!isTauri()) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  const unlistenTauri = await listen<{ requests?: OpenArchiveRequest[] }>(
    'blp-open-requested',
    (event) => {
      const requests = event.payload?.requests ?? []
      if (requests.length > 0) onRequests(requests)
    },
  )
  const onAndroidHint = () => {
    void takePendingOpenArchives().then((requests) => {
      if (requests.length > 0) onRequests(requests)
    })
  }
  window.addEventListener('branchloom:open-archive-hint', onAndroidHint)
  return () => {
    unlistenTauri()
    window.removeEventListener('branchloom:open-archive-hint', onAndroidHint)
  }
}

export interface GedcomExchangeSummary {
  people: number
  relationships: number
  places: number
  warnings: string[]
  skippedCustomRelationships?: number
  skippedAssociationRelationships?: number
  skippedRelationTypes?: number
  skippedRelationshipReason?: string
}

export interface GedcomExportPreview {
  people: number
  relationships: number
  places: number
  skippedCustomRelationships: number
  skippedAssociationRelationships: number
  skippedRelationTypes?: number
  skippedRelationshipReason?: string
  warnings: string[]
}

export function summarizeGedcomRelationshipLoss(
  relationships: readonly Relationship[],
  relationTypes: readonly RelationType[] = [],
): {
  skippedCustomRelationships: number
  skippedAssociationRelationships: number
  skippedRelationTypes: number
  skippedRelationshipReason?: string
} {
  let skippedCustomRelationships = 0
  let skippedAssociationRelationships = 0
  for (const rel of relationships) {
    if (rel.category === 'association') {
      skippedAssociationRelationships += 1
      skippedCustomRelationships += 1
    } else if (rel.type === 'custom') {
      skippedCustomRelationships += 1
    }
  }
  const skippedRelationTypes = relationTypes.length
  const skippedRelationshipReason = skippedCustomRelationships > 0 || skippedRelationTypes > 0
    ? t('GEDCOM 仅支持标准亲属与伴侣关系；自定义关系词表与非亲属关联关系不会写入 GEDCOM，请使用 .blp 进行完整备份。')
    : undefined
  return {
    skippedCustomRelationships,
    skippedAssociationRelationships,
    skippedRelationTypes,
    skippedRelationshipReason,
  }
}

export interface GedcomImportResult extends GedcomExchangeSummary {
  projectId: string
}

export async function exportProjectGedcom(
  projectId: string,
  path: string,
): Promise<GedcomExchangeSummary> {
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke<GedcomExchangeSummary>('export_project_gedcom', {
    input: { projectId, path, overwrite: false },
  })
}

export async function importProjectGedcom(
  path: string,
  overwrite = false,
): Promise<GedcomImportResult> {
  const { invoke } = await import('@tauri-apps/api/core')
  const result = await invoke<{
    projectId: string
    summary: GedcomExchangeSummary
  }>('import_project_gedcom', {
    input: { projectId: '', path, overwrite },
  })
  return { projectId: result.projectId, ...result.summary }
}

export async function requestNativeRepositoryRefresh(
  repository: BranchloomRepository,
): Promise<void> {
  await refreshNativeRepository(repository, true)
  window.dispatchEvent(new Event(NATIVE_STATE_REFRESHED_EVENT))
}

export function startNativeRepositoryRefresh(
  repository: BranchloomRepository,
  intervalMilliseconds = 1_000,
): () => void {
  let refreshing = false
  const refresh = async () => {
    if (refreshing) return
    refreshing = true
    try {
      if (await refreshNativeRepository(repository)) {
        window.dispatchEvent(new Event(NATIVE_STATE_REFRESHED_EVENT))
      }
    } catch {
      // Polling is best effort; foreground reads and writes surface actionable storage errors.
    } finally {
      refreshing = false
    }
  }
  const onFocus = () => { void refresh() }
  const timer = window.setInterval(() => { void refresh() }, intervalMilliseconds)
  window.addEventListener('focus', onFocus)
  return () => {
    window.clearInterval(timer)
    window.removeEventListener('focus', onFocus)
  }
}

class MemoryStorage implements PrototypeStorage {
  private values = new Map<string, string>()

  get length() {
    return this.values.size
  }

  getItem(key: string) {
    return this.values.get(key) ?? null
  }

  key(index: number) {
    return [...this.values.keys()][index] ?? null
  }

  removeItem(key: string) {
    this.values.delete(key)
  }

  setItem(key: string, value: string) {
    this.values.set(key, value)
  }

  seed(state: NormalizedStatePayload) {
    this.values.set(PROTOTYPE_STORAGE_KEY, state.stateJson)
    this.values.set(SNAPSHOT_PAYLOADS_STORAGE_KEY, state.snapshotPayloadsJson)
  }

  snapshot() {
    return new Map(this.values)
  }

  restore(snapshot: ReadonlyMap<string, string>) {
    this.values = new Map(snapshot)
  }
}

const mutatingMethods = new Set<keyof BranchloomRepository>([
  'createProject',
  'updateProject',
  'deleteProject',
  'savePerson',
  'softDeletePerson',
  'saveOrganization',
  'deleteOrganization',
  'saveCareer',
  'saveOrganizationWithCareer',
  'deleteCareer',
  'savePersonTitle',
  'deletePersonTitle',
  'saveRelationType',
  'deleteRelationType',
  'importRelationTypePreset',
  'saveRelationship',
  'deleteRelationship',
  'savePersonWithRelationship',
  'saveEvent',
  'deleteEvent',
  'savePlace',
  'deletePlace',
  'saveSource',
  'deleteSource',
  'saveCitation',
  'saveCitationWithAttachmentLinks',
  'deleteCitation',
  'saveAttachment',
  'locateAttachment',
  'deleteAttachment',
  'saveAttachmentLink',
  'createSnapshot',
  'mergePeople',
  'cleanupProject',
  'restoreSnapshot',
  'resetDemo',
  'undo',
  'redo',
])

type RuntimeMediaState = {
  projects?: Array<Record<string, unknown>>
  people?: Array<Record<string, unknown>>
  attachments?: Array<Record<string, unknown>>
}

function stripRuntimeMedia(state: RuntimeMediaState) {
  state.projects?.forEach((project) => { delete project.coverUrl })
  state.people?.forEach((person) => { delete person.avatarUrl })
  state.attachments?.forEach((attachment) => { delete attachment.previewUrl })
}

function normalizedStatePayload(storage: PrototypeStorage): NormalizedStatePayload {
  const stateJson = storage.getItem(PROTOTYPE_STORAGE_KEY)
  const snapshotPayloadsJson = storage.getItem(SNAPSHOT_PAYLOADS_STORAGE_KEY)
  if (stateJson === null || snapshotPayloadsJson === null) {
    throw new RepositoryError('storage', t('本地数据库状态不完整，无法安全保存'))
  }
  const state = JSON.parse(stateJson) as RuntimeMediaState
  stripRuntimeMedia(state)
  const snapshotPayloads = JSON.parse(snapshotPayloadsJson) as Record<string, RuntimeMediaState>
  Object.values(snapshotPayloads).forEach(stripRuntimeMedia)
  return {
    stateJson: JSON.stringify(state),
    snapshotPayloadsJson: JSON.stringify(snapshotPayloads),
  }
}

function bytesDataUrl(bytes: number[], mimeType: string): string {
  let binary = ''
  const chunkSize = 16_384
  for (let index = 0; index < bytes.length; index += chunkSize) {
    binary += String.fromCharCode(...bytes.slice(index, index + chunkSize))
  }
  return `data:${mimeType};base64,${window.btoa(binary)}`
}

async function hydrateRuntimeMedia(
  payload: NormalizedStatePayload,
  readAttachment: (projectId: string, contentHash: string) => Promise<number[]>,
): Promise<NormalizedStatePayload> {
  const state = JSON.parse(payload.stateJson) as {
    projects: Array<Record<string, unknown>>
    people: Array<Record<string, unknown>>
    attachments: Array<Record<string, unknown>>
    attachmentLinks: Array<Record<string, unknown>>
  }
  const attachments = new Map(state.attachments.map((attachment) => [attachment.id, attachment]))
  for (const link of state.attachmentLinks) {
    if (link.role !== 'avatar' && link.role !== 'cover' && link.role !== 'media') continue
    const attachment = attachments.get(link.attachmentId)
    if (!attachment || typeof attachment.contentHash !== 'string' || typeof attachment.projectId !== 'string') continue
    try {
      const bytes = await readAttachment(attachment.projectId, attachment.contentHash)
      const url = bytesDataUrl(bytes, typeof attachment.mimeType === 'string' ? attachment.mimeType : 'application/octet-stream')
      if (link.role === 'media') {
        attachment.previewUrl = url
      } else if (link.role === 'avatar') {
        const person = state.people.find(({ id }) => id === link.targetId)
        if (person) person.avatarUrl = url
      } else {
        const project = state.projects.find(({ id }) => id === link.targetId)
        if (project) project.coverUrl = url
      }
    } catch {
      attachment.missing = true
    }
  }
  return { ...payload, stateJson: JSON.stringify(state) }
}

export async function setLocalAttachment(
  projectId: string,
  targetType: 'project' | 'person',
  targetId: string,
  role: 'cover' | 'avatar',
  file: File,
): Promise<void> {
  await nativeDataRequest('set_local_attachment', '/attachment/set-local', {
    projectId,
    targetType,
    targetId,
    role,
    name: file.name,
    mimeType: file.type || 'application/octet-stream',
    bytes: Array.from(new Uint8Array(await file.arrayBuffer())),
  })
}

export interface ImportedLocalAttachment {
  name: string
  mimeType: string
  size: number
  contentHash: string
  alreadyStored: boolean
}

export async function importLocalAttachment(
  projectId: string,
  file: File,
  expectedHash?: string,
): Promise<ImportedLocalAttachment> {
  return nativeDataRequest('import_attachment', '/attachment/import', {
    projectId,
    name: file.name,
    mimeType: file.type || 'application/octet-stream',
    bytes: Array.from(new Uint8Array(await file.arrayBuffer())),
    expectedHash,
  })
}

export async function localAttachmentExists(
  projectId: string,
  contentHash: string,
): Promise<boolean> {
  return nativeDataRequest('attachment_exists', '/attachment/exists', { projectId, contentHash })
}

async function readLocalAttachment(projectId: string, contentHash: string): Promise<number[]> {
  return nativeDataRequest('read_attachment', '/attachment/read', { projectId, contentHash })
}

async function savePublicationPdf(projectId: string, jobId: string, title: string): Promise<boolean> {
  const stem = title.trim().replace(/[\\/:*?"<>|\u0000-\u001f]/g, '-').replace(/\.+$/g, '')
  const fileName = `${Array.from(stem).slice(0, 70).join('') || t('族谱')}.pdf`
  if (isTauri()) {
    const { save } = await import('@tauri-apps/plugin-dialog')
    const selected = await save({ title: t('保存族谱 PDF'), defaultPath: fileName, filters: [{ name: t('PDF 文档'), extensions: ['pdf'] }] })
    if (!selected) return false
    const path = /^(content|file):\/\//i.test(selected) || selected.toLowerCase().endsWith('.pdf') ? selected : `${selected}.pdf`
    const { invoke } = await import('@tauri-apps/api/core')
    await invoke('save_publication_pdf', { input: { projectId, jobId, path } })
    return true
  }
  const status = await nativeDataRequest<PublicationStatus>('publication_request', '/publication', { operation: 'status', projectId, jobId })
  if (status.state !== 'ready' || status.stale) throw new Error(t('资料已更新或 PDF 尚未完成，请重新生成'))
  const chunks: Uint8Array<ArrayBuffer>[] = []
  for (let offset = 0; offset < status.bytes; offset += 1_048_576) {
    const result = await nativeDataRequest<{ data: string }>('publication_request', '/publication', { operation: 'read', projectId, jobId, offset, length: Math.min(1_048_576, status.bytes - offset) })
    chunks.push(Uint8Array.from(atob(result.data), (ch) => ch.charCodeAt(0)))
  }
  const url = URL.createObjectURL(new Blob(chunks, { type: 'application/pdf' }))
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = fileName
  anchor.click()
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000)
  return true
}

async function nativeDataRequest<T>(
  command: string,
  webPath: string,
  input: Record<string, unknown>,
): Promise<T> {
  if (isTauri()) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<T>(command, { input })
  }
  return webBridgeRequest<T>(webPath, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input),
  })
}

async function webBridgeRequest<T>(path: string, init?: RequestInit): Promise<T> {
  let response: Response
  try {
    response = await fetch(`/__branchloom${path}`, {
      cache: 'no-store',
      ...init,
    })
  } catch (error) {
    throw new RepositoryError(
      'storage',
      t('无法连接本地数据服务，请通过 Branchloom 的 Web 启动命令打开页面'),
      { cause: error },
    )
  }
  const body = await response.json().catch(() => null) as { error?: string; code?: string } | T | null
  if (!response.ok) {
    const rawMessage = body && typeof body === 'object' && 'error' in body && body.error
      ? body.error
      : t('本地数据服务请求失败（{0}）', [response.status])
    const detailCode = body && typeof body === 'object' && 'code' in body && typeof body.code === 'string'
      ? body.code
      : undefined
    const errorCode = response.status === 404
      ? 'not-found'
      : response.status === 400
        ? 'validation'
        : response.status === 409
          ? 'conflict'
          : 'storage'
    const message = detailCode && !rawMessage.includes(detailCode) ? `${detailCode}: ${rawMessage}` : rawMessage
    throw new RepositoryError(errorCode, message, { detailCode })
  }
  return body as T
}

export async function createTauriRepository(
  gateway: NativeStateGateway,
): Promise<BranchloomRepository> {
  const storage = new MemoryStorage()
  const loaded = await gateway.load()
  let revision = loaded.revision
  if (loaded.state) storage.seed(loaded.state)

  const createDelegate = () => {
    try {
      const snapshotPayloads = storage.getItem(SNAPSHOT_PAYLOADS_STORAGE_KEY)
      if (snapshotPayloads !== null) parseSnapshotPayloads(snapshotPayloads)
      return new BrowserPrototypeRepository({ storage, invalidStatePolicy: 'throw' })
    } catch (error) {
      throw new RepositoryError(
        'corrupt',
        t('本地资料格式不受当前版本支持；为了保护数据，应用已停止加载且不会写入'),
        { cause: error },
      )
    }
  }

  let delegate = createDelegate()
  if (!loaded.state) {
    revision = await gateway.save(normalizedStatePayload(storage), revision)
  }

  function installSnapshot(snapshot: NativeStateSnapshot, force = false): boolean {
    if (!force && snapshot.revision === revision) return false
    if (!snapshot.state) {
      throw new RepositoryError('storage', t('本地数据库中没有可刷新的项目状态'))
    }
    storage.seed(snapshot.state)
    delegate = createDelegate()
    revision = snapshot.revision
    return true
  }

  return new Proxy({} as BranchloomRepository, {
    get(_target, property) {
      if (property === 'getDataRevision') return () => revision
      if (property === 'publication' && gateway.publication) {
        return async <T>(input: PublicationRequest): Promise<T> => {
          const result = await gateway.publication!<T>(input)
          if (input.operation === 'savePlan' || input.operation === 'deletePlan') {
            installSnapshot(await gateway.load(), true)
            notifyProjectDataChanged()
          }
          return result
        }
      }
      if (property === 'savePublicationPdf' && gateway.publication) return savePublicationPdf
      if (property === refreshNativeStateSymbol) {
        return async (force = false) => {
          if (!force && await gateway.revision() === revision) return false
          const current = await gateway.load()
          return installSnapshot(current, force)
        }
      }
      if (property === 'listDuplicateCandidates' && gateway.listDuplicateCandidates) {
        return gateway.listDuplicateCandidates.bind(gateway)
      }
      if (property === 'listRelationTypes' && gateway.listRelationTypes) {
        return gateway.listRelationTypes.bind(gateway)
      }
      if (property === 'getRelationTypeUsage' && gateway.getRelationTypeUsage) {
        return gateway.getRelationTypeUsage.bind(gateway)
      }
      if (property === 'saveRelationType' && gateway.saveRelationType) {
        const saveRelationType = gateway.saveRelationType.bind(gateway)
        return async (relationType: RelationType, expectedRevision?: number): Promise<RelationType> => {
          const saved = await saveRelationType(relationType, expectedRevision)
          installSnapshot(await gateway.load(), true)
          notifyProjectDataChanged()
          return saved
        }
      }
      if (property === 'deleteRelationType' && gateway.deleteRelationType) {
        const deleteRelationType = gateway.deleteRelationType.bind(gateway)
        return async (projectId: string, relationTypeId: string): Promise<void> => {
          await deleteRelationType(projectId, relationTypeId)
          installSnapshot(await gateway.load(), true)
          notifyProjectDataChanged()
        }
      }
      if (property === 'importRelationTypePreset' && gateway.importRelationTypePreset) {
        const importRelationTypePreset = gateway.importRelationTypePreset.bind(gateway)
        return async (projectId: string, presetKey: string): Promise<RelationTypePresetImportResult> => {
          const result = await importRelationTypePreset(projectId, presetKey)
          installSnapshot(await gateway.load(), true)
          notifyProjectDataChanged()
          return result
        }
      }
      if (property === 'mergePeople' && gateway.applyMutation) {
        const applyMutation = gateway.applyMutation.bind(gateway)
        return async ({ expectedRevision = revision, ...input }: PersonMergeInput): Promise<PersonMergeResult> => {
          const outcome = await applyMutation('mergePeople', [input], expectedRevision)
          const result = outcome.result as PersonMergeResult
          try {
            installSnapshot(await gateway.load(), true)
            return {
              ...result,
              retainedPerson: await delegate.getPerson(result.retainedPerson.id),
              issues: await delegate.inspectProject(result.snapshot.projectId),
            }
          } catch {
            // The commit succeeded. The regular refresh can retry loading the new data.
            return result
          } finally {
            notifyProjectDataChanged()
          }
        }
      }
      const member = Reflect.get(delegate, property)
      if (typeof member !== 'function') return member
      if (!mutatingMethods.has(property as keyof BranchloomRepository)) {
        return member.bind(delegate)
      }
      return async (...args: unknown[]) => {
        if (property === 'createSnapshot' && gateway.createManualSnapshot) {
          const [projectId, reason, note] = args as [string, Snapshot['reason'], string]
          if (reason === 'manual') {
            const result = await gateway.createManualSnapshot(projectId, note)
            installSnapshot(await gateway.load(), true)
            notifyProjectDataChanged()
            return result.snapshot
          }
        }
        if (gateway.applyMutation) {
          installSnapshot(await gateway.load())
          const outcome = await gateway.applyMutation(String(property), args, revision)
          revision = outcome.revision
          installSnapshot(await gateway.load(), true)
          notifyProjectDataChanged()
          return outcome.result
        }
        installSnapshot(await gateway.load())
        const before = storage.snapshot()
        const currentMember = Reflect.get(delegate, property)
        const result = await currentMember.apply(delegate, args)
        try {
          revision = await gateway.save(normalizedStatePayload(storage), revision)
        } catch (error) {
          storage.restore(before)
          delegate = createDelegate()
          throw new RepositoryError(
            'storage',
            t('本地数据库写入失败，本次修改已撤销'),
            { cause: error },
          )
        }
        notifyProjectDataChanged()
        return result
      }
    },
  })
}

export const tauriStateGateway: NativeStateGateway = {
  publication: (input) => nativeDataRequest('publication_request', '/publication', { ...input }),
  async revision() {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<number>('data_revision')
  },
  async load() {
    const { invoke } = await import('@tauri-apps/api/core')
    const snapshot = await invoke<NativeStateSnapshot>('load_normalized_state')
    if (snapshot.state) snapshot.state = await hydrateRuntimeMedia(snapshot.state, readLocalAttachment)
    return snapshot
  },
  async save(state, expectedRevision) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<number>('synchronize_normalized_state', {
      input: { ...state, expectedRevision },
    })
  },
  async createManualSnapshot(projectId, note) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<NativeManualSnapshotResult>('create_manual_snapshot', {
      input: { projectId, note },
    })
  },
  async listDuplicateCandidates(projectId) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<DuplicateCandidate[]>('list_duplicate_candidates', {
      input: { projectId },
    })
  },
  async listRelationTypes(projectId) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<RelationType[]>('list_relation_types', {
      input: { projectId },
    })
  },
  async saveRelationType(relationType, expectedRevision) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<RelationType>('save_relation_type', {
      input: expectedRevision === undefined ? { relationType } : { relationType, expectedRevision },
    })
  },
  async deleteRelationType(projectId, relationTypeId) {
    const { invoke } = await import('@tauri-apps/api/core')
    await invoke<null>('delete_relation_type', {
      input: { projectId, relationTypeId },
    })
  },
  async getRelationTypeUsage(projectId, relationTypeId) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<RelationTypeUsage>('get_relation_type_usage', {
      input: { projectId, relationTypeId },
    })
  },
  async importRelationTypePreset(projectId, presetKey) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<RelationTypePresetImportResult>('import_relation_type_preset', {
      input: { projectId, presetKey },
    })
  },
  async applyMutation(method, args, expectedRevision) {
    const { invoke } = await import('@tauri-apps/api/core')
    return invoke<NativeMutationResult>('apply_desktop_mutation', {
      input: { method, args, expectedRevision },
    })
  },
}

export const webStateGateway: NativeStateGateway = {
  publication: (input) => nativeDataRequest('publication_request', '/publication', { ...input }),
  revision: () => webBridgeRequest<number>('/revision'),
  async load() {
    const snapshot = await webBridgeRequest<NativeStateSnapshot>('/state')
    if (snapshot.state) snapshot.state = await hydrateRuntimeMedia(snapshot.state, readLocalAttachment)
    return snapshot
  },
  save: (state, expectedRevision) => webBridgeRequest<number>('/state', {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...state, expectedRevision }),
  }),
  createManualSnapshot: (projectId, note) => webBridgeRequest<NativeManualSnapshotResult>(
    '/snapshot/create',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ projectId, note }),
    },
  ),
  listDuplicateCandidates: (projectId) => webBridgeRequest<DuplicateCandidate[]>(
    '/duplicates/list',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ projectId }),
    },
  ),
  listRelationTypes: (projectId) => webBridgeRequest<RelationType[]>(
    '/relation-types/list',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ projectId }),
    },
  ),
  saveRelationType: (relationType, expectedRevision) => webBridgeRequest<RelationType>(
    '/relation-types/save',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(expectedRevision === undefined ? { relationType } : { relationType, expectedRevision }),
    },
  ),
  deleteRelationType: async (projectId, relationTypeId) => {
    await webBridgeRequest<null>(
      '/relation-types/delete',
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ projectId, relationTypeId }),
      },
    )
  },
  getRelationTypeUsage: (projectId, relationTypeId) => webBridgeRequest<RelationTypeUsage>(
    '/relation-types/usage',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ projectId, relationTypeId }),
    },
  ),
  importRelationTypePreset: (projectId, presetKey) => webBridgeRequest<RelationTypePresetImportResult>(
    '/relation-types/import-preset',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ projectId, presetKey }),
    },
  ),
  applyMutation: (method, args, expectedRevision) => webBridgeRequest<NativeMutationResult>(
    '/mutation/apply',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ method, args, expectedRevision }),
    },
  ),
}
