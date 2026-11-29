<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { RouterView, useRoute } from 'vue-router'
import AppNotificationCenter from './app/components/AppNotificationCenter.vue'
import { useSessionStore } from './app/stores/session'
import OpenArchiveDialog from './features/exchange/components/OpenArchiveDialog.vue'
import { DEFAULT_PROJECT_DISPLAY_STYLE, normalizeProjectDisplayStyle } from './shared/domain/displayStyle'
import { NATIVE_STATE_REFRESHED_EVENT } from './shared/repository/TauriRepository'

const nativeStateRevision = ref(0)
const route = useRoute()
const session = useSessionStore()

function applyAppTheme(theme = DEFAULT_PROJECT_DISPLAY_STYLE.theme) {
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.appTheme = theme
  }
}

watch(
  () => session.currentProject?.displayStyle?.theme,
  () => {
    const resolved = normalizeProjectDisplayStyle(session.currentProject?.displayStyle)
    applyAppTheme(resolved.theme)
  },
  { immediate: true, flush: 'sync' },
)

function refreshRouteState() {
  if (!route.meta.refreshInPlace) nativeStateRevision.value += 1
}

onMounted(() => window.addEventListener(NATIVE_STATE_REFRESHED_EVENT, refreshRouteState))
onBeforeUnmount(() => {
  window.removeEventListener(NATIVE_STATE_REFRESHED_EVENT, refreshRouteState)
  applyAppTheme(DEFAULT_PROJECT_DISPLAY_STYLE.theme)
})
</script>

<template>
  <div class="app-root">
    <RouterView :key="nativeStateRevision" />
    <OpenArchiveDialog />
    <AppNotificationCenter />
  </div>
</template>

<style scoped>
.app-root {
  min-height: 100%;
}
</style>
