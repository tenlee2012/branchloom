<script setup lang="ts">
import { t } from '../../../shared/i18n'
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseDialog from '../../../design-system/BaseDialog.vue'
import StatusBadge from '../../../design-system/StatusBadge.vue'
import { getPrimaryName } from '../../../shared/domain/personNames'
import {
  formatCertaintyAndTraditionBadge,
  formatRelationTypeSentence,
} from '../../../shared/domain/relationTypes'
import type { Person, RelationType, Relationship } from '../../../shared/domain/types'

const props = defineProps<{
  open: boolean
  projectId: string
  relationType?: RelationType
  relationships: readonly Relationship[]
  people: readonly Person[]
}>()

const emit = defineEmits<{
  close: []
}>()

const peopleById = computed(() => new Map(props.people.map((person) => [person.id, person])))

const referencing = computed(() => {
  const target = props.relationType
  if (!target) return []
  return props.relationships
    .filter((rel) => rel.type === 'custom' && rel.relationTypeId === target.id)
    .map((rel) => {
      const fromPerson = peopleById.value.get(rel.fromPersonId)
      const toPerson = peopleById.value.get(rel.toPersonId)
      const fromName = fromPerson ? getPrimaryName(fromPerson) : t('未知人物')
      const toName = toPerson ? getPrimaryName(toPerson) : t('未知人物')
      return {
        relationship: rel,
        fromPerson,
        toPerson,
        fromName,
        toName,
        sentence: formatRelationTypeSentence(target, fromName, toName),
        badge: formatCertaintyAndTraditionBadge(rel.certainty, rel.tradition),
      }
    })
})
</script>

<template>
  <BaseDialog
    :open="open"
    :title="relationType ? `${t('查看引用')} · ${relationType.name}` : t('查看引用')"
    :description="t('引用关系 {0} 条', [referencing.length])"
    :close-label="t('关闭')"
    @close="emit('close')"
  >
    <div class="relation-references">
      <ul v-if="referencing.length" class="relation-references__list">
        <li
          v-for="item in referencing"
          :key="item.relationship.id"
          class="relation-references__item"
          :data-relationship-id="item.relationship.id"
        >
          <div class="relation-references__copy">
            <strong>{{ item.sentence }}</strong>
            <div class="relation-references__meta">
              <StatusBadge v-if="item.badge" tone="warning">{{ item.badge }}</StatusBadge>
              <small v-if="item.relationship.notes">{{ item.relationship.notes }}</small>
            </div>
          </div>
          <div class="relation-references__links">
            <RouterLink
              v-if="item.fromPerson"
              :to="{ name: 'person-detail', params: { projectId, personId: item.fromPerson.id } }"
              @click="emit('close')"
            >
              {{ item.fromName }}
            </RouterLink>
            <RouterLink
              v-if="item.toPerson && item.toPerson.id !== item.fromPerson?.id"
              :to="{ name: 'person-detail', params: { projectId, personId: item.toPerson.id } }"
              @click="emit('close')"
            >
              {{ item.toName }}
            </RouterLink>
            <RouterLink
              :to="{
                name: 'project-tree',
                params: { projectId },
                query: { relationship: item.relationship.id },
              }"
              @click="emit('close')"
            >
              {{ t('查看资料') }}
            </RouterLink>
          </div>
        </li>
      </ul>
      <p v-else class="relation-references__empty" role="status">
        {{ t('引用关系 {0} 条', [0]) }}
      </p>
      <footer class="relation-references__footer">
        <BaseButton variant="secondary" @click="emit('close')">
          {{ t('关闭') }}
        </BaseButton>
      </footer>
    </div>
  </BaseDialog>
</template>

<style scoped>
.relation-references {
  display: grid;
  gap: var(--space-4);
}

.relation-references__list {
  display: grid;
  gap: var(--space-2);
  margin: 0;
  padding: 0;
  list-style: none;
}

.relation-references__item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-3);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-muted-surface);
}

.relation-references__copy {
  display: grid;
  gap: var(--space-1);
  min-width: 0;
}

.relation-references__meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}

.relation-references__meta small,
.relation-references__empty {
  color: var(--color-muted);
}

.relation-references__links {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.relation-references__links a {
  color: var(--color-primary);
  font-size: .85rem;
  font-weight: 650;
  text-decoration: none;
}

.relation-references__links a:hover {
  text-decoration: underline;
}

.relation-references__footer {
  display: flex;
  justify-content: flex-end;
}
</style>
