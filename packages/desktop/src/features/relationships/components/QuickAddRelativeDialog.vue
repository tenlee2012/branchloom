<script setup lang="ts">
import { localizeSystemMessage, t } from '../../../shared/i18n'
import { IconArrowsExchange } from '@tabler/icons-vue'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useSessionStore } from '../../../app/stores/session'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseDialog from '../../../design-system/BaseDialog.vue'
import BaseField from '../../../design-system/BaseField.vue'
import BaseSelectControl from '../../../design-system/BaseSelectControl.vue'
import { getPrimaryName } from '../../../shared/domain/personNames'
import { formatRelationTypeSentence } from '../../../shared/domain/relationTypes'
import type {
  BuiltinParentRelation,
  BuiltinPartnerRelation,
  Person,
  RelationType,
  Relationship,
} from '../../../shared/domain/types'
import { useBranchloomRepository } from '../../../shared/repository/injection'
import {
  CUSTOM_TYPE_PREFIX,
  createRelationshipId,
  parentRelationshipOptions,
  partnerRelationshipOptions,
  relationshipDisplayLabel,
} from '../composables/useRelationshipEditor'
import RelationTypeLinePreview from './RelationTypeLinePreview.vue'

type QuickRelativePreset = 'parent' | 'partner' | 'child' | 'custom'

const props = withDefaults(defineProps<{
  open: boolean
  projectId: string
  person: Person
  preset?: QuickRelativePreset
}>(), { preset: 'custom' })
const emit = defineEmits<{
  close: []
  saved: [person: Person, relationship: Relationship, additionalRelationships?: Relationship[]]
}>()
const repository = useBranchloomRepository()
const session = useSessionStore()
const relativeName = ref('')
const category = ref<Relationship['category']>('parent')
const selectedType = ref('')
const direction = ref<'relative-is-parent' | 'current-is-parent'>('relative-is-parent')
const relationTypes = ref<RelationType[]>([])
const currentParentOnly = '__current-parent-only__'
const additionalParentId = ref('')
const additionalParentType = ref('')
const additionalParentError = ref('')
const additionalParentTypeError = ref('')
const parentCandidates = ref<Array<{ person: Person; label: string }>>([])
const loadingParents = ref(false)
const parentLoadFailure = ref('')
let parentRequest = 0
let relationTypesRequest = 0
const saving = ref(false)
const validationError = ref('')
const relationshipTypeError = ref('')
const saveFailure = ref('')
const confirmClose = ref(false)
const baseline = ref('')
const dirty = computed(() => draftFingerprint() !== baseline.value)
const builtinTypeOptions = computed(() => {
  if (category.value === 'parent') return parentRelationshipOptions
  if (category.value === 'partner') return partnerRelationshipOptions
  return []
})
const customTypeOptions = computed(() =>
  relationTypes.value.filter((item) => item.topology === category.value))
const customParentTypes = computed(() =>
  relationTypes.value.filter((item) => item.topology === 'parent'))
const selectedRelationType = computed<RelationType | undefined>(() => {
  if (!selectedType.value.startsWith(CUSTOM_TYPE_PREFIX)) return undefined
  const id = selectedType.value.slice(CUSTOM_TYPE_PREFIX.length)
  return customTypeOptions.value.find((item) => item.id === id)
})
const isDirected = computed(() => {
  if (category.value === 'parent') return true
  if (category.value === 'partner') return false
  return selectedRelationType.value?.direction === 'directed'
})
const personName = computed(() => getPrimaryName(props.person))
const previewSentence = computed(() => {
  if (!selectedRelationType.value) return ''
  const otherName = relativeName.value.trim() || t('关联人物')
  const currentIsFrom = direction.value === 'current-is-parent'
  return formatRelationTypeSentence(
    selectedRelationType.value,
    currentIsFrom ? personName.value : otherName,
    currentIsFrom ? otherName : personName.value,
  )
})
const addingChild = computed(() => category.value === 'parent' && direction.value === 'current-is-parent')
const additionalParent = computed(() => parentCandidates.value.find(({ person }) => person.id === additionalParentId.value)?.person)
const dialogTitle = computed(() => {
  if (props.preset === 'parent') return t('为{0}添加父母', [personName.value])
  if (props.preset === 'partner') return t('为{0}添加伴侣', [personName.value])
  if (props.preset === 'child') return t('为{0}添加子女', [personName.value])
  return t('添加人物与关系')
})
const dialogDescription = computed(() => props.preset === 'custom'
  ? t('创建一个新人物，并设置其与当前人物的关系。')
  : t('快捷项已带入关系方向，请补充姓名并确认关系性质。'))

async function loadRelationTypes() {
  const request = ++relationTypesRequest
  const projectId = props.projectId
  try {
    const loaded = await repository.listRelationTypes(projectId)
    if (request === relationTypesRequest && projectId === props.projectId) {
      relationTypes.value = loaded
    }
  } catch {
    if (request === relationTypesRequest) relationTypes.value = []
  }
}

watch(() => [props.open, props.person.id, props.projectId, props.preset] as const, ([open]) => {
  if (open) {
    reset()
    void loadRelationTypes()
  } else {
    confirmClose.value = false
  }
}, { immediate: true })

watch(category, () => {
  selectedType.value = ''
})

watch(() => [props.open && addingChild.value, props.person.id, props.projectId] as const, ([active]) => {
  parentRequest += 1
  parentCandidates.value = []
  additionalParentId.value = ''
  additionalParentType.value = ''
  additionalParentError.value = ''
  additionalParentTypeError.value = ''
  parentLoadFailure.value = ''
  loadingParents.value = false
  if (active) void loadParentCandidates()
}, { immediate: true })

watch(additionalParentId, () => {
  additionalParentType.value = ''
  additionalParentError.value = ''
  additionalParentTypeError.value = ''
})

onBeforeUnmount(() => {
  parentRequest += 1
  relationTypesRequest += 1
})

async function loadParentCandidates() {
  const request = ++parentRequest
  const personId = props.person.id
  const projectId = props.projectId
  loadingParents.value = true
  parentLoadFailure.value = ''
  try {
    const [relationships, loadedRelationTypes] = await Promise.all([
      repository.listRelationships(projectId),
      repository.listRelationTypes(projectId).catch(() => relationTypes.value),
    ])
    const labelsByPerson = new Map<string, Set<string>>()
    for (const relationship of relationships) {
      if (relationship.projectId !== projectId || relationship.category !== 'partner'
        || (relationship.fromPersonId !== personId && relationship.toPersonId !== personId)) continue
      const relativeId = relationship.fromPersonId === personId ? relationship.toPersonId : relationship.fromPersonId
      if (relativeId === personId) continue
      const labels = labelsByPerson.get(relativeId) ?? new Set<string>()
      labels.add(relationshipDisplayLabel(relationship, personId, undefined, loadedRelationTypes))
      labelsByPerson.set(relativeId, labels)
    }
    const people = await Promise.all([...labelsByPerson.keys()].map((id) => repository.getPerson(id)))
    if (request !== parentRequest) return
    parentCandidates.value = people
      .filter((person) => person.projectId === projectId && !person.deletedAt)
      .map((person) => ({ person, label: `${getPrimaryName(person)}（${[...labelsByPerson.get(person.id)!].join('、')}）` }))
      .sort((left, right) => getPrimaryName(left.person).localeCompare(getPrimaryName(right.person), 'zh-CN')
        || left.person.id.localeCompare(right.person.id))
  } catch (error) {
    if (request !== parentRequest) return
    parentLoadFailure.value = error instanceof Error ? localizeSystemMessage(error.message) : t('另一位家长的候选资料无法读取')
  } finally {
    if (request === parentRequest) loadingParents.value = false
  }
}

function reset() {
  relativeName.value = ''
  category.value = props.preset === 'partner' ? 'partner' : 'parent'
  selectedType.value = ''
  direction.value = props.preset === 'child' ? 'current-is-parent' : 'relative-is-parent'
  additionalParentId.value = ''
  additionalParentType.value = ''
  additionalParentError.value = ''
  additionalParentTypeError.value = ''
  validationError.value = ''
  relationshipTypeError.value = ''
  saveFailure.value = ''
  baseline.value = draftFingerprint()
}

function draftFingerprint(): string {
  return JSON.stringify({
    relativeName: relativeName.value,
    category: category.value,
    selectedType: selectedType.value,
    direction: direction.value,
    additionalParentId: addingChild.value ? additionalParentId.value : '',
    additionalParentType: addingChild.value ? additionalParentType.value : '',
  })
}

function flipDirection() {
  if (!isDirected.value) return
  direction.value = direction.value === 'current-is-parent' ? 'relative-is-parent' : 'current-is-parent'
}

function requestClose() {
  if (saving.value) return
  if (dirty.value) confirmClose.value = true
  else emit('close')
}

function discardAndClose() {
  confirmClose.value = false
  reset()
  emit('close')
}

function createDrafts(name: string): { person: Person; relationship: Relationship } {
  const personId = createRelationshipId('person')
  const person: Person = {
    id: personId,
    projectId: props.projectId,
    names: [{ value: name, type: 'personal', primary: true, notes: '' }],
    sex: 'unknown',
    status: 'unknown',
    biography: '',
    notes: '',
    sourceIds: [],
    updatedAt: new Date().toISOString(),
  }
  const relationshipId = createRelationshipId('relationship')
  if (!selectedType.value) throw new Error(t('请选择关系性质。'))
  const isCustom = selectedType.value.startsWith(CUSTOM_TYPE_PREFIX)
  const customId = isCustom ? selectedType.value.slice(CUSTOM_TYPE_PREFIX.length) : undefined

  if (category.value === 'association') {
    if (!customId) throw new Error(t('请选择关系性质。'))
    return {
      person,
      relationship: {
        id: relationshipId,
        projectId: props.projectId,
        category: 'association',
        type: 'custom',
        relationTypeId: customId,
        fromPersonId: direction.value === 'current-is-parent' ? props.person.id : personId,
        toPersonId: direction.value === 'current-is-parent' ? personId : props.person.id,
        notes: '',
        sourceIds: [],
      },
    }
  }
  if (category.value === 'partner') {
    return {
      person,
      relationship: {
        id: relationshipId,
        projectId: props.projectId,
        category: 'partner',
        type: isCustom ? 'custom' : selectedType.value as BuiltinPartnerRelation,
        ...(customId ? { relationTypeId: customId } : {}),
        fromPersonId: props.person.id,
        toPersonId: personId,
        notes: '',
        sourceIds: [],
      },
    }
  }
  return {
    person,
    relationship: {
      id: relationshipId,
      projectId: props.projectId,
      category: 'parent',
      type: isCustom ? 'custom' : selectedType.value as BuiltinParentRelation,
      ...(customId ? { relationTypeId: customId } : {}),
      fromPersonId: direction.value === 'relative-is-parent' ? personId : props.person.id,
      toPersonId: direction.value === 'relative-is-parent' ? props.person.id : personId,
      notes: '',
      sourceIds: [],
    },
  }
}

async function submit() {
  if (saving.value || (addingChild.value && (loadingParents.value || parentLoadFailure.value))) return
  const name = relativeName.value.trim()
  validationError.value = ''
  relationshipTypeError.value = ''
  additionalParentError.value = ''
  additionalParentTypeError.value = ''
  if (!name) {
    validationError.value = t('请填写人物姓名。')
  }
  if (!selectedType.value) {
    relationshipTypeError.value = t('请选择关系性质。')
  }
  if (addingChild.value && parentCandidates.value.length) {
    if (!additionalParentId.value) {
      additionalParentError.value = t('请选择另一位家长，或选择仅关联当前家长。')
    } else if (additionalParentId.value !== currentParentOnly) {
      if (!additionalParent.value) additionalParentError.value = t('所选家长无法读取，请重新选择。')
      if (!additionalParentType.value) additionalParentTypeError.value = t('请选择另一位家长与孩子的关系。')
    }
  }
  if (validationError.value || relationshipTypeError.value || additionalParentError.value || additionalParentTypeError.value) return
  const drafts = createDrafts(name)
  const additionalIsCustom = additionalParentType.value.startsWith(CUSTOM_TYPE_PREFIX)
  const additionalCustomId = additionalIsCustom ? additionalParentType.value.slice(CUSTOM_TYPE_PREFIX.length) : undefined
  const additionalRelationships: Relationship[] = addingChild.value && additionalParent.value && additionalParentType.value
    ? [{
      id: createRelationshipId('relationship'),
      projectId: props.projectId,
      category: 'parent',
      type: additionalIsCustom ? 'custom' : additionalParentType.value as BuiltinParentRelation,
      ...(additionalCustomId ? { relationTypeId: additionalCustomId } : {}),
      fromPersonId: additionalParent.value.id,
      toPersonId: drafts.person.id,
      notes: '',
      sourceIds: [],
    }]
    : []
  saving.value = true
  saveFailure.value = ''
  session.saveStatus = 'saving'
  session.saveError = undefined
  try {
    const saved = additionalRelationships.length
      ? await repository.savePersonWithRelationship(drafts.person, drafts.relationship, additionalRelationships)
      : await repository.savePersonWithRelationship(drafts.person, drafts.relationship)
    await session.refreshHistory(repository)
    session.saveStatus = 'saved'
    if (additionalRelationships.length) emit('saved', saved.person, saved.relationship, additionalRelationships)
    else emit('saved', saved.person, saved.relationship)
    emit('close')
  } catch (error) {
    const details = error instanceof Error ? localizeSystemMessage(error.message) : t('本地资料暂时无法写入')
    saveFailure.value = details
    session.saveStatus = 'failed'
    session.saveError = details
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <BaseDialog
    :open="open"
    :title="dialogTitle"
    :description="dialogDescription"
    :close-label="t('关闭添加人物与关系')"
    @close="requestClose"
  >
    <form class="quick-relative" novalidate @submit.prevent="submit">
      <BaseField id="quick-relative-name" :label="t('姓名')" required :error="validationError">
        <input
          id="quick-relative-name"
          v-model="relativeName"
          name="relativeName"
          autocomplete="off"
          required
        />
      </BaseField>

      <div class="quick-relative__grid">
        <BaseField id="quick-relative-category" :label="t('关系大类')">
          <BaseSelectControl>
            <select id="quick-relative-category" v-model="category" name="category">
              <option value="parent">{{ t('亲子与照护') }}</option>
              <option value="partner">{{ t('伴侣') }}</option>
              <option value="association">{{ t('关联关系') }}</option>
            </select>
          </BaseSelectControl>
        </BaseField>
        <BaseField
          id="quick-relative-type"
          v-slot="{ describedBy, invalid }"
          :label="t('关系性质')"
          required
          :error="relationshipTypeError"
        >
          <BaseSelectControl>
            <select
              id="quick-relative-type"
              v-model="selectedType"
              name="relationshipType"
              required
              :aria-describedby="describedBy"
              :aria-invalid="invalid || undefined"
            >
              <option value="" disabled>{{ t('请选择关系性质') }}</option>
              <template v-if="category === 'association'">
                <option
                  v-for="item in customTypeOptions"
                  :key="item.id"
                  :value="`${CUSTOM_TYPE_PREFIX}${item.id}`"
                >
                  {{ item.name }}
                </option>
              </template>
              <template v-else>
                <optgroup :label="t('内置类型')">
                  <option
                    v-for="option in builtinTypeOptions"
                    :key="option.value"
                    :value="option.value"
                  >
                    {{ option.label }}
                  </option>
                </optgroup>
                <optgroup v-if="customTypeOptions.length" :label="t('自定义类型')">
                  <option
                    v-for="item in customTypeOptions"
                    :key="item.id"
                    :value="`${CUSTOM_TYPE_PREFIX}${item.id}`"
                  >
                    {{ item.name }}
                  </option>
                </optgroup>
              </template>
            </select>
          </BaseSelectControl>
        </BaseField>
      </div>

      <BaseField v-if="category === 'parent'" id="quick-relative-direction" :label="t('关系方向')">
        <BaseSelectControl>
          <select id="quick-relative-direction" v-model="direction" name="direction">
            <option value="relative-is-parent">{{ t('新人物是当前人物的父母或监护人') }}</option>
            <option value="current-is-parent">{{ t('当前人物是新人物的父母或监护人') }}</option>
          </select>
        </BaseSelectControl>
      </BaseField>

      <div v-if="previewSentence && selectedRelationType" class="quick-relative__preview" role="status">
        <div class="quick-relative__preview-copy">
          <RelationTypeLinePreview
            :line-style="selectedRelationType.lineStyle"
            :color-token="selectedRelationType.colorToken"
            :direction="selectedRelationType.direction"
            compact
          />
          <span>{{ previewSentence }}</span>
        </div>
        <BaseButton
          v-if="isDirected"
          :name="t('反转方向')"
          variant="secondary"
          size="sm"
          @click="flipDirection"
        >
          <IconArrowsExchange :size="16" aria-hidden="true" />{{ t('反转方向') }}
        </BaseButton>
      </div>

      <section v-if="addingChild" class="quick-relative__parents" :aria-label="t('子女的家长关联')">
        <p v-if="loadingParents" role="status">{{ t('正在读取另一位家长的候选资料…') }}</p>
        <div v-else-if="parentLoadFailure" class="quick-relative__error" role="alert">
          <p>{{ t('另一位家长的候选资料读取失败：{0}', [parentLoadFailure]) }}</p>
          <BaseButton :name="t('重新读取家长候选')" variant="secondary" @click="loadParentCandidates">{{ t('重新读取') }}</BaseButton>
        </div>
        <template v-else-if="parentCandidates.length">
          <BaseField
            id="quick-relative-additional-parent"
            v-slot="{ describedBy, invalid }"
            :label="t('另一位家长')"
            :hint="t('请确认是否同时关联另一位家长；也可以只关联当前家长。')"
            required
            :error="additionalParentError"
          >
            <BaseSelectControl>
              <select
                id="quick-relative-additional-parent"
                v-model="additionalParentId"
                name="additionalParentId"
                required
                :disabled="saving"
                :aria-describedby="describedBy"
                :aria-invalid="invalid || undefined"
              >
                <option value="" disabled>{{ t('请选择另一位家长或仅关联当前家长') }}</option>
                <option :value="currentParentOnly">{{ t('仅关联当前家长') }}</option>
                <option v-for="candidate in parentCandidates" :key="candidate.person.id" :value="candidate.person.id">{{ candidate.label }}</option>
              </select>
            </BaseSelectControl>
          </BaseField>
          <BaseField
            v-if="additionalParent"
            id="quick-relative-additional-parent-type"
            v-slot="{ describedBy, invalid }"
            :label="t('另一位家长与孩子的关系')"
            required
            :error="additionalParentTypeError"
          >
            <BaseSelectControl>
              <select
                id="quick-relative-additional-parent-type"
                v-model="additionalParentType"
                name="additionalParentType"
                required
                :disabled="saving"
                :aria-describedby="describedBy"
                :aria-invalid="invalid || undefined"
              >
                <option value="" disabled>{{ t('请选择关系性质') }}</option>
                <option v-for="option in parentRelationshipOptions" :key="option.value" :value="option.value">{{ option.label }}</option>
                <option
                  v-for="item in customParentTypes"
                  :key="item.id"
                  :value="`${CUSTOM_TYPE_PREFIX}${item.id}`"
                >
                  {{ item.name }}
                </option>
              </select>
            </BaseSelectControl>
          </BaseField>
          <p v-if="additionalParent" class="quick-relative__parent-summary" role="status">{{ t('{0}和{1}都将与新子女关联。', [personName, getPrimaryName(additionalParent)]) }}</p>
        </template>
        <p v-else class="quick-relative__parent-summary">{{ t('尚无伴侣记录，将只关联当前家长。另一位家长可在孩子档案的“家庭关系”中添加。') }}</p>
      </section>

      <div v-if="saveFailure" class="quick-relative__error" role="alert">
        <strong>{{ t('添加失败，人物和关系均未写入。') }}</strong>
        <p>{{ saveFailure }}</p>
      </div>

      <footer class="quick-relative__actions">
        <BaseButton :name="t('取消')" variant="secondary" :disabled="saving" @click="requestClose">{{ t('取消') }}</BaseButton>
        <BaseButton :name="t('添加并关联')" type="submit" :loading="saving" :disabled="addingChild && (loadingParents || Boolean(parentLoadFailure))">{{ t('添加并关联') }}</BaseButton>
      </footer>
    </form>
  </BaseDialog>

  <BaseDialog
    :open="confirmClose"
    :title="t('放弃未保存的人物与关系？')"
    :description="t('关闭后，姓名和关系选择不会保留。')"
    :close-label="t('继续添加人物')"
    @close="confirmClose = false"
  >
    <div class="quick-relative__actions">
      <BaseButton variant="secondary" @click="confirmClose = false">{{ t('继续填写') }}</BaseButton>
      <BaseButton variant="danger" @click="discardAndClose">{{ t('放弃修改') }}</BaseButton>
    </div>
  </BaseDialog>
</template>

<style scoped>
.quick-relative { display: grid; gap: var(--space-4); }
.quick-relative__grid { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-4); }
.quick-relative input { box-sizing: border-box; width: 100%; min-height: 2.5rem; padding: var(--space-2) var(--space-3); border: 1px solid var(--color-border); border-radius: var(--radius-sm); background: var(--color-surface); color: var(--color-text); }
.quick-relative__preview { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-3); padding: var(--space-3); border: 1px solid var(--color-border); border-radius: var(--radius-sm); background: var(--color-muted-surface); }
.quick-relative__preview-copy { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); font-weight: 600; }
.quick-relative__error { padding: var(--space-3); border-radius: var(--radius-sm); background: var(--color-danger-surface); color: var(--color-danger); }
.quick-relative__error p { margin-bottom: 0; }
.quick-relative__actions { display: flex; justify-content: flex-end; gap: var(--space-3); }
.quick-relative__parents { display: grid; gap: var(--space-3); padding-top: var(--space-3); border-top: 1px solid var(--color-border); }
.quick-relative__parent-summary { margin: 0; color: var(--color-muted); font-size: .8125rem; }
@media (max-width: 28rem) { .quick-relative__grid { grid-template-columns: 1fr; } }
</style>
