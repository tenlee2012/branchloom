<script setup lang="ts">
import { getLocale, t } from '../../../shared/i18n'
import { computed, ref } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { IconArrowsExchange, IconRoute, IconUsersGroup } from '@tabler/icons-vue'
import BaseButton from '../../../design-system/BaseButton.vue'
import StatusBadge from '../../../design-system/StatusBadge.vue'
import { getPrimaryName } from '../../../shared/domain/personNames'
import { describePersonKinshipAndAssociations } from '../../../shared/domain/kinship'
import { useBranchloomRepository } from '../../../shared/repository/injection'
import RelationTypeLinePreview from '../../relationships/components/RelationTypeLinePreview.vue'
import KinshipPersonPicker from '../components/KinshipPersonPicker.vue'
import { useKinshipFamily } from '../composables/useKinshipFamily'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => String(route.params.projectId ?? ''))
const { people, relationships, relationTypes, state, error, loadedCount, incomplete, reload } = useKinshipFamily(useBranchloomRepository(), projectId)
const fromId = computed(() => typeof route.query.from === 'string' ? route.query.from : '')
const toId = computed(() => typeof route.query.to === 'string' ? route.query.to : '')
const from = computed(() => people.value.find(({ id }) => id === fromId.value))
const to = computed(() => people.value.find(({ id }) => id === toId.value))
const fromName = computed(() => from.value ? getPrimaryName(from.value) : '')
const toName = computed(() => to.value ? getPrimaryName(to.value) : '')
const invalidSelection = computed(() => state.value === 'ready' && ((fromId.value && !from.value) || (toId.value && !to.value)))
const canDescribe = computed(() => state.value === 'ready' && !incomplete.value && from.value && to.value)

const forwardResult = computed(() =>
  canDescribe.value
    ? describePersonKinshipAndAssociations(
        people.value,
        relationships.value,
        relationTypes.value,
        fromId.value,
        toId.value,
        getLocale(),
      )
    : undefined)
const reverseResult = computed(() =>
  canDescribe.value
    ? describePersonKinshipAndAssociations(
        people.value,
        relationships.value,
        relationTypes.value,
        toId.value,
        fromId.value,
        getLocale(),
      )
    : undefined)

const hasKinship = computed(() =>
  Boolean(forwardResult.value?.kinshipGroups.length && reverseResult.value?.kinshipGroups.length))
const associations = computed(() => forwardResult.value?.associations ?? [])
const hasAnyRelationship = computed(() => hasKinship.value || associations.value.length > 0)
const primaryForwardPaths = computed(() => forwardResult.value?.kinshipGroups[0]?.paths ?? [])

const navigationError = ref('')
let navigationQueue = Promise.resolve()

function updateSelection(patch: { from?: string; to?: string } | 'swap') {
  const scope = projectId.value
  navigationQueue = navigationQueue.catch(() => undefined).then(async () => {
    if (route.name !== 'project-kinship' || projectId.value !== scope) return
    const changes = patch === 'swap' ? { from: toId.value, to: fromId.value } : patch
    const query = { ...route.query }
    for (const [key, value] of Object.entries(changes)) {
      if (value) query[key] = value
      else delete query[key]
    }
    navigationError.value = ''
    await router.replace({ name: 'project-kinship', params: { projectId: scope }, query })
  }).catch(() => { navigationError.value = t('选择未能更新，请重试。') })
}
</script>

<template>
  <section class="kinship-view" aria-labelledby="kinship-title">
    <header class="kinship-view__heading">
      <h1 id="kinship-title">{{ t('查称呼') }}</h1>
      <p>{{ t('选两个人，看看彼此怎么称呼。') }}</p>
    </header>

    <div v-if="state === 'loading'" class="kinship-view__state" role="status" aria-busy="true">
      <IconUsersGroup :size="36" :stroke-width="1.4" aria-hidden="true" />
      <strong>{{ t('正在读取人物与家庭关系…') }}</strong>
      <span v-if="loadedCount">{{ t('已读取 {0} 位人物', [loadedCount]) }}</span>
    </div>
    <div v-else-if="state === 'error'" class="kinship-view__state" role="alert">
      <strong>{{ t('查询资料未能读取') }}</strong><p>{{ error }}</p>
      <BaseButton variant="secondary" @click="reload">{{ t('重新读取') }}</BaseButton>
    </div>
    <div v-else-if="!people.length" class="kinship-view__state" role="status">
      <IconUsersGroup :size="36" :stroke-width="1.4" aria-hidden="true" />
      <strong>{{ t('这个家谱还没有人物') }}</strong><p>{{ t('先建立人物档案、记录家庭关系，就能在这里查询称呼。') }}</p>
      <RouterLink :to="{ name: 'project-people', params: { projectId } }">{{ t('前往人物档案') }}</RouterLink>
    </div>
    <template v-else>
      <div class="kinship-view__selection">
        <KinshipPersonPicker :label="t('谁来称呼')" :people="people" :model-value="fromId" @update:model-value="updateSelection({ from: $event })" />
        <BaseButton class="kinship-view__swap" variant="secondary" :disabled="!from || !to" :aria-label="t('交换两个人物')" @click="updateSelection('swap')">
          <IconArrowsExchange :size="22" aria-hidden="true" /><span>{{ t('交换') }}</span>
        </BaseButton>
        <KinshipPersonPicker :label="t('称呼谁')" :people="people" :model-value="toId" @update:model-value="updateSelection({ to: $event })" />
      </div>
      <p v-if="navigationError" class="kinship-view__notice" role="alert">{{ navigationError }}</p>
      <p v-if="invalidSelection" class="kinship-view__notice" role="alert">{{ t('所选人物已被移除或不属于当前项目，请重新选择。') }}</p>
      <div v-if="incomplete" class="kinship-view__state" role="alert">
        <strong>{{ t('关系资料不完整，暂无法计算称呼') }}</strong>
        <p>{{ t('部分关系关联的人物资料缺失，请刷新资料或检查家庭关系后重试。') }}</p>
        <BaseButton variant="secondary" @click="reload">{{ t('重新读取') }}</BaseButton>
      </div>
      <div v-else-if="!from || !to" class="kinship-view__state" role="status">
        <IconUsersGroup :size="36" :stroke-width="1.4" aria-hidden="true" />
        <strong>{{ from ? t('选择另一位人物，看看{0}怎么称呼 TA', [fromName]) : t('从两个人的名字开始') }}</strong>
        <p>{{ t('支持搜索当前家谱中的姓名、字号和别名。') }}</p>
      </div>
      <div v-else-if="!hasAnyRelationship" class="kinship-view__state" role="status">
        <IconRoute :size="36" :stroke-width="1.4" aria-hidden="true" />
        <strong>{{ t('当前资料中未找到关系路径') }}</strong>
        <p>{{ t('双方均无已记录的亲属或关联关系') }}</p>
      </div>
      <template v-else>
        <section class="kinship-view__section" data-kinship-section="kinship" aria-labelledby="kinship-terms-title">
          <div class="kinship-view__section-header">
            <h2 id="kinship-terms-title">{{ t('亲属称呼') }}</h2>
            <StatusBadge v-if="forwardResult && forwardResult.kinshipGroups.length > 1" tone="info">
              {{ t('多条独立亲属路径') }}
            </StatusBadge>
          </div>

          <template v-if="hasKinship && forwardResult && reverseResult">
            <div class="kinship-view__answers" role="status" :aria-label="t('双向称呼')" aria-live="polite" aria-atomic="true">
              <div class="kinship-view__answer" data-kinship-direction="forward">
                <p>{{ t('{0}叫{1}', [fromName, toName]) }}</p>
                <strong :class="{ 'kinship-view__term--long': forwardResult.kinshipSummary.length > 8 }">
                  {{ forwardResult.kinshipSummary }}
                </strong>
              </div>
              <div class="kinship-view__answer" data-kinship-direction="reverse">
                <p>{{ t('{0}叫{1}', [toName, fromName]) }}</p>
                <strong :class="{ 'kinship-view__term--long': reverseResult.kinshipSummary.length > 8 }">
                  {{ reverseResult.kinshipSummary }}
                </strong>
              </div>
            </div>

            <section
              v-if="forwardResult.kinshipGroups.length > 1"
              class="kinship-view__independent-groups"
              data-kinship-independent-groups
              :aria-label="t('多条独立亲属路径')"
            >
              <h3>{{ t('多条独立亲属路径') }}</h3>
              <div class="kinship-view__group-grid">
                <article
                  v-for="(group, index) in forwardResult.kinshipGroups"
                  :key="`${group.label}-${index}`"
                  class="kinship-view__group-card"
                >
                  <div class="kinship-view__group-head">
                    <strong>{{ group.label }}</strong>
                    <StatusBadge v-if="index > 0" tone="neutral">{{ t('同时也是') }}</StatusBadge>
                  </div>
                  <ul>
                    <li v-for="path in group.paths" :key="path">{{ path }}</li>
                  </ul>
                </article>
              </div>
            </section>

            <section class="kinship-view__paths" aria-labelledby="kinship-path-title">
              <div class="kinship-view__path-heading">
                <h2 id="kinship-path-title">{{ t('关系路径') }}</h2>
                <span>{{ t('从{0}出发', [fromName]) }}</span>
              </div>
              <p v-if="fromId === toId" class="kinship-view__path">{{ t('选中的是同一位人物。') }}</p>
              <p v-else class="kinship-view__path">
                <IconRoute :size="22" aria-hidden="true" /><span>{{ primaryForwardPaths[0] }}</span>
              </p>
              <details v-if="primaryForwardPaths.length > 1">
                <summary>{{ t('查看其他 {0} 条最短关系路径', [primaryForwardPaths.length - 1]) }}</summary>
                <ul><li v-for="path in primaryForwardPaths.slice(1)" :key="path">{{ path }}</li></ul>
              </details>
            </section>
          </template>

          <p v-else class="kinship-view__empty-inline" role="status">
            {{ t('暂无亲属路径，但存在以下关联关系') }}
          </p>
        </section>

        <section class="kinship-view__section kinship-view__associations" data-kinship-section="associations" aria-labelledby="kinship-associations-title">
          <div class="kinship-view__section-header">
            <h2 id="kinship-associations-title">{{ t('其他关联关系') }}</h2>
            <StatusBadge tone="neutral">{{ t('{0} 项', [associations.length]) }}</StatusBadge>
          </div>

          <ul v-if="associations.length" class="kinship-view__association-list">
            <li
              v-for="item in associations"
              :key="item.relationshipId"
              class="kinship-view__association-card"
              :data-association-id="item.relationshipId"
            >
              <div class="kinship-view__association-head">
                <RelationTypeLinePreview
                  v-if="item.relationType"
                  :line-style="item.relationType.lineStyle"
                  :color-token="item.relationType.colorToken"
                  :direction="item.relationType.direction"
                  compact
                />
                <strong>{{ item.relationTypeName }}</strong>
                <StatusBadge v-if="item.certaintyBadge" tone="warning">{{ item.certaintyBadge }}</StatusBadge>
              </div>
              <p class="kinship-view__association-sentence">{{ item.sentence }}</p>
              <dl class="kinship-view__association-roles" :aria-label="t('双向角色')">
                <div>
                  <dt>{{ t('{0}叫{1}', [fromName, toName]) }}</dt>
                  <dd>{{ item.fromSourceLabel }}</dd>
                </div>
                <div>
                  <dt>{{ t('{0}叫{1}', [toName, fromName]) }}</dt>
                  <dd>{{ item.fromTargetLabel }}</dd>
                </div>
              </dl>
            </li>
          </ul>
          <p v-else class="kinship-view__empty-inline">{{ t('暂无关联关系') }}</p>
        </section>
      </template>
      <footer class="kinship-view__footer">
        <p>{{ t('根据已记录的最短关系路径推算；资料不全时，可能无法确定唯一称呼。') }}</p>
        <RouterLink v-if="from" :to="{ name: 'project-tree', params: { projectId }, query: { personId: from.id, previewPersonId: from.id } }">{{ t('在家谱中查看') }}</RouterLink>
      </footer>
    </template>
  </section>
</template>

<style scoped>
.kinship-view { width: min(62rem, 100%); margin: clamp(0rem, 2vw, 1.5rem) auto; padding: clamp(1.25rem, 4vw, 3rem); border: 1px solid var(--color-border); border-radius: var(--radius-lg); background: var(--color-surface); }
.kinship-view a { color: var(--color-primary); font-weight: 650; text-underline-offset: .2em; }
.kinship-view__heading { margin-bottom: 2.5rem; }
.kinship-view__heading h1 { margin: 0; font-family: var(--font-heading); font-size: clamp(1.75rem, 3vw, 2.5rem); font-weight: 650; }
.kinship-view__heading p { margin: .65rem 0 0; color: var(--color-muted); line-height: 1.6; }
.kinship-view__selection { display: grid; grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr); align-items: end; gap: 1.25rem; padding-bottom: 2.5rem; }
.kinship-view__swap { min-width: 3.5rem; align-self: center; margin-top: 1.75rem; padding: .5rem; }
.kinship-view__swap :deep(.base-button__content) { flex-direction: column; gap: .25rem; font-size: .75rem; }
.kinship-view__section { padding: 1.5rem 0; border-top: 1px solid var(--color-border); }
.kinship-view__section-header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .75rem; margin-bottom: 1.25rem; }
.kinship-view__section-header h2 { margin: 0; font-family: var(--font-heading); font-size: 1.25rem; }
.kinship-view__answers { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); padding: 2rem 0; border-block: 1px solid var(--color-border); }
.kinship-view__answer { display: flex; min-width: 0; flex-direction: column; align-items: center; justify-content: center; gap: 1rem; padding: .5rem 1.25rem; text-align: center; overflow-wrap: anywhere; }
.kinship-view__answer + .kinship-view__answer { border-left: 1px solid var(--color-border); }
.kinship-view__answer p { margin: 0; font-size: 1rem; line-height: 1.65; }
.kinship-view__answer strong { max-width: 100%; color: var(--color-primary-strong); font-family: var(--font-heading); font-size: clamp(2.5rem, 5.5vw, 4.5rem); font-weight: 650; line-height: 1.25; }
.kinship-view__answer .kinship-view__term--long { font-size: clamp(1.25rem, 2.6vw, 2rem); line-height: 1.6; }
.kinship-view__independent-groups { padding: 1.5rem 0 0; }
.kinship-view__independent-groups h3 { margin: 0 0 .85rem; font-family: var(--font-heading); font-size: 1rem; color: var(--color-muted); }
.kinship-view__group-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr)); gap: 1rem; }
.kinship-view__group-card { display: grid; gap: .6rem; padding: 1rem; border: 1px solid var(--color-border); border-radius: var(--radius-md); background: var(--color-muted-surface); }
.kinship-view__group-head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .5rem; }
.kinship-view__group-card ul { margin: 0; padding-left: 1.15rem; color: var(--color-muted); font-size: .875rem; line-height: 1.65; }
.kinship-view__paths { padding: 1.5rem 0 0; }
.kinship-view__path-heading { display: flex; flex-wrap: wrap; align-items: baseline; gap: .75rem; }
.kinship-view__path-heading h2 { margin: 0; font-family: var(--font-heading); font-size: 1.125rem; }
.kinship-view__path-heading > span { color: var(--color-muted); font-size: .8125rem; overflow-wrap: anywhere; }
.kinship-view__path { display: flex; align-items: flex-start; gap: .75rem; margin: 1.25rem 0 0; font-size: 1rem; line-height: 1.85; overflow-wrap: anywhere; }
.kinship-view__path > svg { flex: 0 0 auto; margin-top: .25rem; color: var(--color-primary); }
.kinship-view__paths details { margin-top: 1.25rem; font-size: .875rem; line-height: 1.8; }
.kinship-view__paths summary { padding: .35rem 0; color: var(--color-primary); cursor: pointer; }
.kinship-view__paths li { margin: .5rem 0; overflow-wrap: anywhere; }
.kinship-view__association-list { display: grid; gap: 1rem; margin: 0; padding: 0; list-style: none; }
.kinship-view__association-card { display: grid; gap: .75rem; padding: 1rem 1.25rem; border: 1px solid var(--color-border); border-radius: var(--radius-md); background: var(--color-muted-surface); }
.kinship-view__association-head { display: flex; flex-wrap: wrap; align-items: center; gap: .6rem; }
.kinship-view__association-sentence { margin: 0; font-weight: 600; line-height: 1.6; }
.kinship-view__association-roles { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .75rem; margin: 0; padding-top: .5rem; border-top: 1px solid var(--color-border); }
.kinship-view__association-roles dt { color: var(--color-muted); font-size: .78rem; }
.kinship-view__association-roles dd { margin: .2rem 0 0; font-weight: 650; }
.kinship-view__empty-inline { margin: 0; color: var(--color-muted); font-size: .9rem; }
.kinship-view__footer { display: flex; align-items: flex-start; justify-content: space-between; gap: 1.5rem; padding-top: 1.5rem; border-top: 1px solid var(--color-border); }
.kinship-view__footer p { max-width: 36rem; margin: 0; color: var(--color-muted); font-size: .8125rem; line-height: 1.7; }
.kinship-view__footer a { flex: 0 0 auto; padding: .2rem 0; font-size: .875rem; }
.kinship-view__state { display: flex; min-height: 14rem; flex-direction: column; align-items: center; justify-content: center; gap: .75rem; padding: 1.5rem 0; border-top: 1px solid var(--color-border); text-align: center; overflow-wrap: anywhere; }
.kinship-view__state > svg { margin-bottom: .5rem; color: var(--color-primary); }
.kinship-view__state p, .kinship-view__state > span { max-width: 36rem; margin: 0; color: var(--color-muted); line-height: 1.7; }
.kinship-view__notice { margin: 0 0 1rem; color: var(--color-danger); font-size: .875rem; line-height: 1.7; }
@media (max-width: 40rem) {
  .kinship-view__heading { margin-bottom: 1.75rem; }
  .kinship-view__selection { grid-template-columns: minmax(0, 1fr); gap: .75rem; padding-bottom: 1.5rem; }
  .kinship-view__swap { justify-self: end; min-height: 2.75rem; margin: 0; padding: .5rem .75rem; }
  .kinship-view__swap :deep(.base-button__content) { flex-direction: row; }
  .kinship-view__answers { padding: 1.5rem 0; }
  .kinship-view__answer { gap: .75rem; padding: .25rem .6rem; }
  .kinship-view__answer p { font-size: .8125rem; }
  .kinship-view__association-roles { grid-template-columns: 1fr; }
  .kinship-view__footer { flex-direction: column; gap: .75rem; }
  .kinship-view__footer a { min-height: 2.75rem; display: inline-flex; align-items: center; }
}
</style>
