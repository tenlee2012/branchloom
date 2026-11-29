<script setup lang="ts">
import { t } from '../../../shared/i18n'
import {
  IconBook2,
  IconEdit,
  IconEye,
  IconFocusCentered,
  IconUserPlus,
  IconUsersGroup,
} from '@tabler/icons-vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseDrawer from '../../../design-system/BaseDrawer.vue'
import { getPrimaryName } from '../../../shared/domain/personNames'
import {
  formatCertaintyAndTraditionBadge,
  formatCustomRelationPerspectiveLabel,
} from '../../../shared/domain/relationTypes'
import { useRelationTypesStore } from '../../../app/stores/relationTypes'
import type { Person, RelationType, Relationship } from '../../../shared/domain/types'
import { relationshipDisplayLabel } from '../../relationships/composables/useRelationshipEditor'
import personPlaceholder from '../../../assets/person-placeholder.png'

const props = defineProps<{
  open: boolean
  person: Person | undefined
  relationships: Relationship[]
  people: Person[]
  relationTypes?: RelationType[]
  collapsed: boolean
  isCenter: boolean
  inline?: boolean
}>()
const route = useRoute()
const router = useRouter()
const relationTypesStore = useRelationTypesStore()
const emit = defineEmits<{
  close: []
  center: [personId: string]
  toggleBranch: [personId: string]
  quickAdd: []
}>()

function primaryName(person: Person) {
  return getPrimaryName(person)
}

function relativePerson(relationship: Relationship): Person | undefined {
  if (!props.person) return undefined
  const id = relationship.fromPersonId === props.person.id ? relationship.toPersonId : relationship.fromPersonId
  return props.people.find((candidate) => candidate.id === id)
}

function relativeName(relationship: Relationship) {
  const person = relativePerson(relationship)
  return person ? primaryName(person) : t('未知人物')
}

function formatRelationshipLabel(relationship: Relationship): string {
  if (!props.person) return ''
  let label: string
  if (relationship.type === 'custom') {
    const relationType = relationship.relationTypeId
      ? props.relationTypes?.find(({ id }) => id === relationship.relationTypeId)
        ?? relationTypesStore.getById(relationship.relationTypeId, props.person.projectId)
      : undefined
    if (relationType) {
      label = formatCustomRelationPerspectiveLabel(relationType, relationship.fromPersonId === props.person.id)
    } else {
      label = relationship.category === 'association' ? t('关联关系') : t('自定义关系')
    }
  } else {
    label = relationshipDisplayLabel(relationship, props.person.id, relativePerson(relationship))
  }
  const badge = formatCertaintyAndTraditionBadge(relationship.certainty, relationship.tradition)
  return badge ? `${label} ${badge}` : label
}

function treeReturnPath(person: Person): string {
  return router.resolve({
    name: 'project-tree',
    params: { projectId: person.projectId },
    query: { ...route.query, previewPersonId: person.id },
  }).fullPath
}
</script>

<template>
  <BaseDrawer
    :open="open && Boolean(person)"
    :inline="inline"
    :title="person ? t('研究视图：{0}的家庭关系', [primaryName(person)]) : t('人物研究视图')"
    :close-label="t('关闭人物预览')"
    @close="emit('close')"
  >
    <article v-if="person" class="person-preview">
      <span class="visually-hidden">{{ t('{0}的人物预览 · 添加人物', [primaryName(person)]) }}</span>
      <header>
        <img class="person-preview__avatar" :src="person.avatarUrl || personPlaceholder" :alt="t('{0}的头像', [primaryName(person)])" />
        <div class="person-preview__identity"><p>{{ person.status === 'living' ? t('在世') : person.status === 'deceased' ? t('已故') : t('状态未知') }}</p><h3>{{ primaryName(person) }}</h3></div>
        <div class="person-preview__header-actions">
          <RouterLink
            class="person-preview__header-action person-preview__header-detail"
            :to="{ name: 'person-detail', params: { projectId: person.projectId, personId: person.id } }"
            :aria-label="t('查看人物详情：{0}', [primaryName(person)])"
            :title="t('查看人物详情：{0}', [primaryName(person)])"
          >
            <IconEye :size="20" :stroke-width="1.8" aria-hidden="true" />
          </RouterLink>
          <RouterLink
            class="person-preview__header-action person-preview__header-edit"
            :to="{
              name: 'person-edit',
              params: { projectId: person.projectId, personId: person.id },
              query: { returnTo: treeReturnPath(person) },
            }"
            :aria-label="t('编辑人物：{0}', [primaryName(person)])"
            :title="t('编辑人物：{0}', [primaryName(person)])"
          >
            <IconEdit :size="20" :stroke-width="1.8" aria-hidden="true" />
          </RouterLink>
        </div>
      </header>
      <dl>
        <div><dt>{{ t('出生') }}</dt><dd>{{ person.birth?.display ?? t('未记录') }}</dd></div>
        <div><dt>{{ t('死亡') }}</dt><dd>{{ person.death?.display ?? t('未记录') }}</dd></div>
      </dl>
      <p class="person-preview__bio">{{ person.biography || t('还没有生平摘要。') }}</p>
      <section aria-labelledby="preview-relationships">
        <h4 id="preview-relationships">{{ t('直接关系') }}</h4>
        <ul v-if="relationships.length">
          <li v-for="relationship in relationships" :key="relationship.id">
            <strong>{{ formatRelationshipLabel(relationship) }}</strong>
            <span>{{ relativeName(relationship) }}</span>
          </li>
        </ul>
        <p v-else>{{ t('还没有记录关系。') }}</p>
      </section>
      <section class="person-preview__sources" aria-labelledby="preview-sources">
        <div class="person-preview__section-title">
          <h4 id="preview-sources">{{ t('关键来源（{0}）', [person.sourceIds?.length ?? 0]) }}</h4>
          <span>{{ t('查看全部来源') }}</span>
        </div>
        <article v-if="person.sourceIds?.length">
          <span class="person-preview__source-number">1</span>
          <div>
            <strong>{{ t('家庭档案与人物记录') }}</strong>
            <p>{{ t('已关联 {0} 项原始资料，可在资料来源中查看引用位置与摘录。', [person.sourceIds?.length ?? 0]) }}</p>
          </div>
        </article>
        <p v-else>{{ t('还没有关联资料来源。') }}</p>
      </section>
      <footer>
        <RouterLink class="person-preview__kinship" :to="{ name: 'project-kinship', params: { projectId: person.projectId }, query: { from: person.id, returnTo: treeReturnPath(person) } }">
          <IconUsersGroup :size="18" aria-hidden="true" />{{ t('查称呼') }} </RouterLink>
        <BaseButton :name="t('添加人物')" variant="secondary" @click="emit('quickAdd')"><IconUserPlus :size="18" aria-hidden="true" />{{ t('添加人物') }}</BaseButton>
        <BaseButton v-if="!isCenter" :name="t('设为中心人物')" variant="secondary" @click="emit('center', person.id)"><IconFocusCentered :size="18" aria-hidden="true" />{{ t('设为中心') }}</BaseButton>
        <BaseButton :class="{ 'person-preview__full-width': isCenter }" :name="collapsed ? t('展开{0}分支', [primaryName(person)]) : t('收起{0}分支', [primaryName(person)])" variant="secondary" @click="emit('toggleBranch', person.id)">
          {{ collapsed ? t('展开分支') : t('收起分支') }}
        </BaseButton>
        <RouterLink class="person-preview__view-sources" :to="{ name: 'project-sources', params: { projectId: person.projectId } }"><IconBook2 :size="18" aria-hidden="true" />{{ t('查看来源') }}</RouterLink>
      </footer>
    </article>
  </BaseDrawer>
</template>

<style scoped>
.person-preview { display: grid; gap: 1.15rem; color: var(--color-text); }
.person-preview header { display: flex; align-items: center; gap: var(--space-3); }
.person-preview__avatar { width: 4.25rem; height: 4.25rem; border-radius: 50%; object-fit: cover; }
.person-preview__identity { min-width: 0; flex: 1; }
.person-preview__header-actions { display: flex; flex: 0 0 auto; gap: var(--space-2); }
.person-preview__header-action { display: inline-grid; width: 2.5rem; height: 2.5rem; place-items: center; border: 1px solid var(--color-border); border-radius: var(--radius-sm); color: var(--color-primary); text-decoration: none; transition: background-color 160ms ease, border-color 160ms ease, transform 160ms ease; }
.person-preview__header-action:hover, .person-preview__header-action:focus-visible { border-color: var(--color-primary); outline: none; background: var(--color-muted-surface); transform: translateY(-1px); }
.person-preview h3, .person-preview header p { margin: 0; }
.person-preview h3 { font-family: var(--font-heading); font-size: 2rem; }
.person-preview header p { color: var(--color-accent); font-size: .75rem; font-weight: 700; }
.person-preview dl { display: grid; grid-template-columns: repeat(2, 1fr); margin: 0; border-block: 1px solid var(--color-border); }
.person-preview dl div { padding: var(--space-3); }
.person-preview dt { color: var(--color-muted); font-size: .7rem; }
.person-preview dd { margin: var(--space-1) 0 0; font-weight: 700; }
.person-preview__bio { padding: var(--space-3); border-radius: var(--radius-sm); background: var(--color-muted-surface); }
.person-preview ul { display: grid; gap: var(--space-2); padding: 0; list-style: none; }
.person-preview li { display: flex; justify-content: space-between; gap: var(--space-3); padding: var(--space-2); border-bottom: 1px solid var(--color-border); }
.person-preview footer { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2); }
.person-preview footer > :is(a, button) { display: inline-flex; min-width: 0; min-height: 2.75rem; align-items: center; justify-content: center; gap: var(--space-2); padding: var(--space-3); border-radius: var(--radius-sm); font-size: .875rem; font-weight: 650; line-height: 1; white-space: nowrap; }
.person-preview footer :deep(svg) { flex-shrink: 0; }
.person-preview__full-width, .person-preview__view-sources { grid-column: 1 / -1; }
.person-preview__kinship { border: 1px solid var(--color-border); background: var(--color-surface); color: var(--color-primary); text-decoration: none; }
.person-preview__kinship:hover { background: var(--color-muted-surface); }
.person-preview__section-title { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
.person-preview__section-title h4 { margin: 0; font-family: var(--font-heading); font-size: 1.05rem; }
.person-preview__section-title span { color: var(--color-primary); font-size: .72rem; }
.person-preview__sources article { display: flex; gap: .7rem; margin-top: .7rem; padding: .8rem; border: 1px solid var(--color-border); border-radius: .35rem; background: var(--color-paper-tint); }
.person-preview__sources article p { margin: .3rem 0 0; color: var(--color-muted); font-size: .72rem; line-height: 1.6; }
.person-preview__source-number { display: grid; width: 1.35rem; height: 1.35rem; flex: 0 0 auto; place-items: center; border-radius: 50%; background: var(--color-primary); color: var(--color-surface); font-size: .7rem; font-weight: 700; }
.person-preview__view-sources { border: 1px solid var(--color-primary); background: var(--color-primary); color: var(--color-surface); text-decoration: none; }
.person-preview__view-sources:hover { opacity: .92; }

:deep(.base-drawer__surface--inline .base-drawer__header) { padding: 1rem 1.15rem; }
:deep(.base-drawer__surface--inline .base-drawer__title) { font-size: 1rem; }
:deep(.base-drawer__surface--inline .base-drawer__body) { padding: 1.15rem; }
</style>
