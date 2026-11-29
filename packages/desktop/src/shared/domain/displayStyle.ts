import { t } from '../i18n'
import type {
  GraphEdgeRouting,
  GraphThemeId,
  ProjectDisplayStyle,
  RelationColorToken,
  ResolvedEdgeRouting,
} from './types'

export const GRAPH_THEME_IDS = ['atelier', 'studio', 'obsidian'] as const satisfies readonly GraphThemeId[]
export const GRAPH_EDGE_ROUTINGS = ['auto', 'orthogonal', 'bezier'] as const satisfies readonly GraphEdgeRouting[]

export const DEFAULT_PROJECT_DISPLAY_STYLE: Readonly<Required<ProjectDisplayStyle>> = {
  theme: 'atelier',
  edgeRouting: 'auto',
}

export interface GraphThemeCustomColorPalette {
  stroke: string
  surface: string
  text: string
}

export interface GraphThemeCanvasPalette {
  background: string
  dotColor: string
  gridBackground: string
  ambientGlow?: string
}

export interface GraphThemeCardPalette {
  style: 'archival' | 'chip' | 'glass'
  background: string
  border: string
  borderWidth: number
  hoverBorder: string
  selectedBackground: string
  selectedBorder: string
  selectedGlow?: string
  searchBackground: string
  searchBorder: string
  deceasedBackground: string
  deceasedBorder: string
  text: string
  mutedText: string
  kinshipText: string
  accent: string
  monogramBg: string
  monogramText: string
  coupleCapsuleBg: string
  coupleCapsuleBorder: string
  radius: number
  width: number
  height: number
  avatarSize: number
}

export interface GraphThemeEdgePalette {
  biological: string
  adoptive: string
  step: string
  guardian: string
  married: string
  partner: string
  engaged: string
  separated: string
  divorced: string
  junctionFill: string
  junctionBorder: string
  labelText: string
  labelBg: string
  labelBorder: string
  highlightStroke: string
  dimmedOpacity: number
}

export interface GraphThemeLegendPalette {
  background: string
  border: string
  text: string
  mutedText: string
  activeChipBg: string
  activeChipBorder: string
  activeChipText: string
}

export interface GraphThemeDefinition {
  id: GraphThemeId
  readonly label: string
  readonly description: string
  defaultEdgeRouting: ResolvedEdgeRouting
  isDark: boolean
  swatches: readonly [string, string, string]
  canvas: GraphThemeCanvasPalette
  card: GraphThemeCardPalette
  edge: GraphThemeEdgePalette
  legend: GraphThemeLegendPalette
  customColorMap: Readonly<Record<RelationColorToken, GraphThemeCustomColorPalette>>
  branchPalette: readonly string[]
}

export const GRAPH_THEMES: Readonly<Record<GraphThemeId, GraphThemeDefinition>> = {
  atelier: {
    id: 'atelier',
    get label() { return t('典藏谱牒') },
    get description() { return t('温润宣纸与深林墨韵') },
    defaultEdgeRouting: 'orthogonal',
    isDark: false,
    swatches: ['#F7F3EC', '#244A3D', '#B65F3C'],
    canvas: {
      background: '#F7F3EC',
      dotColor: 'rgba(130, 118, 102, 0.24)',
      gridBackground: 'radial-gradient(circle, rgba(130, 118, 102, 0.24) 1px, transparent 1px)',
    },
    card: {
      style: 'archival',
      background: '#FFFDF8',
      border: '#D6CCBE',
      borderWidth: 1.5,
      hoverBorder: '#3F6D54',
      selectedBackground: '#EDF4EF',
      selectedBorder: '#244A3D',
      searchBackground: '#FBF2E4',
      searchBorder: '#B65F3C',
      deceasedBackground: '#F4EFE6',
      deceasedBorder: '#BFB5A6',
      text: '#2C2D2A',
      mutedText: '#696159',
      kinshipText: '#244A3D',
      accent: '#B65F3C',
      monogramBg: '#EFE6D8',
      monogramText: '#244A3D',
      coupleCapsuleBg: 'rgba(239, 230, 216, 0.52)',
      coupleCapsuleBorder: 'rgba(182, 95, 60, 0.34)',
      radius: 10,
      width: 214,
      height: 76,
      avatarSize: 38,
    },
    edge: {
      biological: '#244A3D',
      adoptive: '#9B783D',
      step: '#707870',
      guardian: '#4E6B80',
      married: '#B65F3C',
      partner: '#B65F3C',
      engaged: '#C07E4E',
      separated: '#9C625A',
      divorced: '#A04742',
      junctionFill: '#FFFDF8',
      junctionBorder: '#244A3D',
      labelText: '#4B463F',
      labelBg: '#FFFDF8',
      labelBorder: '#E2D9CB',
      highlightStroke: '#244A3D',
      dimmedOpacity: 0.22,
    },
    legend: {
      background: 'rgba(255, 253, 248, 0.94)',
      border: '#D9D0C3',
      text: '#2C2D2A',
      mutedText: '#696159',
      activeChipBg: '#EDF4EF',
      activeChipBorder: '#244A3D',
      activeChipText: '#244A3D',
    },
    customColorMap: {
      neutral: { stroke: '#4B5563', surface: '#F3F4F6', text: '#374151' },
      blue: { stroke: '#1D4ED8', surface: '#EFF6FF', text: '#1E40AF' },
      green: { stroke: '#15803D', surface: '#F0FDF4', text: '#166534' },
      amber: { stroke: '#B45309', surface: '#FFFBEB', text: '#92400E' },
      red: { stroke: '#B91C1C', surface: '#FEF2F2', text: '#991B1B' },
      purple: { stroke: '#6D28D9', surface: '#F5F3FF', text: '#5B21B6' },
      teal: { stroke: '#0F766E', surface: '#F0FDFA', text: '#115E59' },
    },
    branchPalette: ['#244A3D', '#B65F3C', '#4E6B80', '#7D5C38', '#5E5378', '#3F7268'],
  },
  studio: {
    id: 'studio',
    get label() { return t('极简现代') },
    get description() { return t('清透白卡与分支色带') },
    defaultEdgeRouting: 'bezier',
    isDark: false,
    swatches: ['#F7F9FB', '#059669', '#0F172A'],
    canvas: {
      background: '#F7F9FB',
      dotColor: 'rgba(100, 116, 139, 0.22)',
      gridBackground: 'radial-gradient(circle, rgba(100, 116, 139, 0.22) 1px, transparent 1px)',
    },
    card: {
      style: 'chip',
      background: '#FFFFFF',
      border: '#CBD5E1',
      borderWidth: 1.25,
      hoverBorder: '#059669',
      selectedBackground: '#ECFDF5',
      selectedBorder: '#059669',
      searchBackground: '#FFFBEB',
      searchBorder: '#D97706',
      deceasedBackground: '#F8FAFC',
      deceasedBorder: '#CBD5E1',
      text: '#0F172A',
      mutedText: '#475569',
      kinshipText: '#047857',
      accent: '#059669',
      monogramBg: '#E2E8F0',
      monogramText: '#0F172A',
      coupleCapsuleBg: 'rgba(226, 232, 240, 0.45)',
      coupleCapsuleBorder: 'rgba(100, 116, 139, 0.35)',
      radius: 12,
      width: 224,
      height: 74,
      avatarSize: 38,
    },
    edge: {
      biological: '#059669',
      adoptive: '#D97706',
      step: '#64748B',
      guardian: '#0284C7',
      married: '#E11D48',
      partner: '#EC4899',
      engaged: '#F59E0B',
      separated: '#94A3B8',
      divorced: '#DC2626',
      junctionFill: '#FFFFFF',
      junctionBorder: '#059669',
      labelText: '#334155',
      labelBg: '#FFFFFF',
      labelBorder: '#CBD5E1',
      highlightStroke: '#059669',
      dimmedOpacity: 0.2,
    },
    legend: {
      background: 'rgba(255, 255, 255, 0.94)',
      border: '#CBD5E1',
      text: '#0F172A',
      mutedText: '#475569',
      activeChipBg: '#ECFDF5',
      activeChipBorder: '#059669',
      activeChipText: '#047857',
    },
    customColorMap: {
      neutral: { stroke: '#475569', surface: '#F1F5F9', text: '#334155' },
      blue: { stroke: '#2563EB', surface: '#EFF6FF', text: '#1D4ED8' },
      green: { stroke: '#059669', surface: '#ECFDF5', text: '#047857' },
      amber: { stroke: '#D97706', surface: '#FFFBEB', text: '#B45309' },
      red: { stroke: '#DC2626', surface: '#FEF2F2', text: '#B91C1C' },
      purple: { stroke: '#7C3AED', surface: '#F5F3FF', text: '#6D28D9' },
      teal: { stroke: '#0D9488', surface: '#F0FDFA', text: '#0F766E' },
    },
    branchPalette: ['#059669', '#2563EB', '#D97706', '#7C3AED', '#0D9488', '#E11D48'],
  },
  obsidian: {
    id: 'obsidian',
    get label() { return t('暗夜星图') },
    get description() { return t('深邃暗夜与荧光玉色焦点') },
    defaultEdgeRouting: 'orthogonal',
    isDark: true,
    swatches: ['#0F1418', '#4FD1A5', '#E69F5C'],
    canvas: {
      background: '#0F1418',
      dotColor: 'rgba(148, 179, 170, 0.18)',
      gridBackground: 'radial-gradient(circle, rgba(148, 179, 170, 0.18) 1px, transparent 1px)',
      ambientGlow: 'radial-gradient(circle at 50% 35%, rgba(79, 209, 165, 0.12), rgba(20, 42, 46, 0.06) 45%, transparent 75%)',
    },
    card: {
      style: 'glass',
      background: '#182128',
      border: '#2D3C46',
      borderWidth: 1.5,
      hoverBorder: '#4FD1A5',
      selectedBackground: '#1C2E2B',
      selectedBorder: '#4FD1A5',
      selectedGlow: 'rgba(79, 209, 165, 0.32)',
      searchBackground: '#2C251C',
      searchBorder: '#E69F5C',
      deceasedBackground: '#131A20',
      deceasedBorder: '#27333C',
      text: '#F0F4F2',
      mutedText: '#9EB0A8',
      kinshipText: '#4FD1A5',
      accent: '#E69F5C',
      monogramBg: '#23313B',
      monogramText: '#4FD1A5',
      coupleCapsuleBg: 'rgba(24, 33, 40, 0.72)',
      coupleCapsuleBorder: 'rgba(230, 159, 92, 0.45)',
      radius: 10,
      width: 218,
      height: 76,
      avatarSize: 38,
    },
    edge: {
      biological: '#4FD1A5',
      adoptive: '#E69F5C',
      step: '#8FA3B0',
      guardian: '#67B8F7',
      married: '#E69F5C',
      partner: '#F0B27A',
      engaged: '#F5C469',
      separated: '#C98A7A',
      divorced: '#F07178',
      junctionFill: '#182128',
      junctionBorder: '#4FD1A5',
      labelText: '#D9E4E0',
      labelBg: '#182128',
      labelBorder: '#2F404A',
      highlightStroke: '#4FD1A5',
      dimmedOpacity: 0.24,
    },
    legend: {
      background: 'rgba(24, 33, 40, 0.92)',
      border: '#2D3C46',
      text: '#F0F4F2',
      mutedText: '#9EB0A8',
      activeChipBg: '#1C2E2B',
      activeChipBorder: '#4FD1A5',
      activeChipText: '#4FD1A5',
    },
    customColorMap: {
      neutral: { stroke: '#A3B3BC', surface: '#1E2830', text: '#DCE5E9' },
      blue: { stroke: '#60A5FA', surface: '#17253B', text: '#93C5FD' },
      green: { stroke: '#4FD1A5', surface: '#132C26', text: '#6EE7B7' },
      amber: { stroke: '#F5B05C', surface: '#2F2314', text: '#FCD34D' },
      red: { stroke: '#F87171', surface: '#331B1F', text: '#FCA5A5' },
      purple: { stroke: '#B794F4', surface: '#241D35', text: '#D8B4FE' },
      teal: { stroke: '#2DD4BF', surface: '#132A2B', text: '#5EEAD4' },
    },
    branchPalette: ['#4FD1A5', '#E69F5C', '#67B8F7', '#B794F4', '#2DD4BF', '#F87171'],
  },
}

export function isValidGraphThemeId(value: unknown): value is GraphThemeId {
  return typeof value === 'string' && (GRAPH_THEME_IDS as readonly string[]).includes(value)
}

export function isValidGraphEdgeRouting(value: unknown): value is GraphEdgeRouting {
  return typeof value === 'string' && (GRAPH_EDGE_ROUTINGS as readonly string[]).includes(value)
}

export function isValidProjectDisplayStyle(value: unknown): value is ProjectDisplayStyle {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false
  const record = value as Record<string, unknown>
  if (!isValidGraphThemeId(record.theme)) return false
  if (record.edgeRouting !== undefined && !isValidGraphEdgeRouting(record.edgeRouting)) return false
  return true
}

export function normalizeProjectDisplayStyle(
  style?: Partial<ProjectDisplayStyle> | null,
): Required<ProjectDisplayStyle> {
  const theme = style && isValidGraphThemeId(style.theme)
    ? style.theme
    : DEFAULT_PROJECT_DISPLAY_STYLE.theme
  const edgeRouting = style && isValidGraphEdgeRouting(style.edgeRouting)
    ? style.edgeRouting
    : DEFAULT_PROJECT_DISPLAY_STYLE.edgeRouting
  return { theme, edgeRouting }
}

export function resolveEdgeRouting(
  theme: GraphThemeId,
  edgeRouting?: GraphEdgeRouting,
): ResolvedEdgeRouting {
  if (edgeRouting === 'orthogonal' || edgeRouting === 'bezier') return edgeRouting
  return theme === 'studio' ? 'bezier' : 'orthogonal'
}

export function personMonogram(name: string): string {
  const trimmed = name.trim()
  if (!trimmed) return '?'
  const chars = Array.from(trimmed)
  const first = chars[0]
  if (!first) return '?'
  if (/\p{Script=Han}/u.test(first)) return first
  const words = trimmed.split(/[\s·•.\-_]+/).filter(Boolean)
  if (words.length >= 2) {
    const firstInitial = Array.from(words[0]!)[0] ?? ''
    const lastInitial = Array.from(words[words.length - 1]!)[0] ?? ''
    const combined = `${firstInitial}${lastInitial}`.toUpperCase()
    if (combined) return combined
  }
  return first.toUpperCase()
}

function hashSeed(seed: string): number {
  let hash = 2166136261
  for (let index = 0; index < seed.length; index += 1) {
    hash ^= seed.charCodeAt(index)
    hash = Math.imul(hash, 16777619)
  }
  return hash >>> 0
}

export function branchAccentColor(
  personId: string,
  surname: string | undefined,
  themeId: GraphThemeId,
): string {
  const palette = (GRAPH_THEMES[themeId] ?? GRAPH_THEMES.atelier).branchPalette
  const seed = surname?.trim() || personId.trim() || 'branchloom'
  const index = hashSeed(seed) % palette.length
  return palette[index] ?? palette[0]!
}
