import { describe, expect, it } from 'vitest'
import { getLocale, setLocale } from '../i18n'
import { RELATION_COLOR_TOKENS } from './relationTypes'
import {
  DEFAULT_PROJECT_DISPLAY_STYLE,
  GRAPH_EDGE_ROUTINGS,
  GRAPH_THEMES,
  GRAPH_THEME_IDS,
  branchAccentColor,
  isValidGraphEdgeRouting,
  isValidGraphThemeId,
  isValidProjectDisplayStyle,
  normalizeProjectDisplayStyle,
  personMonogram,
  resolveEdgeRouting,
} from './displayStyle'

describe('displayStyle domain model', () => {
  it('defines canonical theme ids, edge routings, and defaults', () => {
    expect(GRAPH_THEME_IDS).toEqual(['atelier', 'studio', 'obsidian'])
    expect(GRAPH_EDGE_ROUTINGS).toEqual(['auto', 'orthogonal', 'bezier'])
    expect(DEFAULT_PROJECT_DISPLAY_STYLE).toEqual({
      theme: 'atelier',
      edgeRouting: 'auto',
    })
  })

  it('resolves edge routing for auto, undefined, and explicit overrides', () => {
    expect(resolveEdgeRouting('atelier')).toBe('orthogonal')
    expect(resolveEdgeRouting('atelier', 'auto')).toBe('orthogonal')
    expect(resolveEdgeRouting('atelier', 'bezier')).toBe('bezier')
    expect(resolveEdgeRouting('studio')).toBe('bezier')
    expect(resolveEdgeRouting('studio', 'auto')).toBe('bezier')
    expect(resolveEdgeRouting('studio', 'orthogonal')).toBe('orthogonal')
    expect(resolveEdgeRouting('obsidian')).toBe('orthogonal')
    expect(resolveEdgeRouting('obsidian', 'auto')).toBe('orthogonal')
    expect(resolveEdgeRouting('obsidian', 'bezier')).toBe('bezier')
  })

  it('validates and normalizes ProjectDisplayStyle values', () => {
    expect(isValidGraphThemeId('atelier')).toBe(true)
    expect(isValidGraphThemeId('studio')).toBe(true)
    expect(isValidGraphThemeId('obsidian')).toBe(true)
    expect(isValidGraphThemeId('unknown')).toBe(false)

    expect(isValidGraphEdgeRouting('auto')).toBe(true)
    expect(isValidGraphEdgeRouting('orthogonal')).toBe(true)
    expect(isValidGraphEdgeRouting('bezier')).toBe(true)
    expect(isValidGraphEdgeRouting('curved')).toBe(false)

    expect(isValidProjectDisplayStyle({ theme: 'atelier' })).toBe(true)
    expect(isValidProjectDisplayStyle({ theme: 'studio', edgeRouting: 'bezier' })).toBe(true)
    expect(isValidProjectDisplayStyle({ theme: 'obsidian', edgeRouting: 'auto' })).toBe(true)
    expect(isValidProjectDisplayStyle({ theme: 'neon' })).toBe(false)
    expect(isValidProjectDisplayStyle({ theme: 'atelier', edgeRouting: 'invalid' })).toBe(false)
    expect(isValidProjectDisplayStyle(null)).toBe(false)
    expect(isValidProjectDisplayStyle('atelier')).toBe(false)

    expect(normalizeProjectDisplayStyle(undefined)).toEqual(DEFAULT_PROJECT_DISPLAY_STYLE)
    expect(normalizeProjectDisplayStyle(null)).toEqual(DEFAULT_PROJECT_DISPLAY_STYLE)
    expect(normalizeProjectDisplayStyle({ theme: 'obsidian' })).toEqual({
      theme: 'obsidian',
      edgeRouting: 'auto',
    })
    expect(normalizeProjectDisplayStyle({ theme: 'studio', edgeRouting: 'orthogonal' })).toEqual({
      theme: 'studio',
      edgeRouting: 'orthogonal',
    })
    expect(normalizeProjectDisplayStyle({
      theme: 'invalid' as 'atelier',
      edgeRouting: 'bad' as 'auto',
    })).toEqual(DEFAULT_PROJECT_DISPLAY_STYLE)
  })

  it('provides complete palettes across all 3 themes and all RelationColorTokens', () => {
    for (const themeId of GRAPH_THEME_IDS) {
      const theme = GRAPH_THEMES[themeId]
      expect(theme.id).toBe(themeId)
      expect(theme.swatches).toHaveLength(3)
      expect(theme.branchPalette.length).toBeGreaterThanOrEqual(4)
      for (const token of RELATION_COLOR_TOKENS) {
        const mapped = theme.customColorMap[token]
        expect(mapped.stroke).toMatch(/^#[0-9a-fA-F]{6}$/)
        expect(mapped.surface).toMatch(/^#[0-9a-fA-F]{6}$/)
        expect(mapped.text).toMatch(/^#[0-9a-fA-F]{6}$/)
      }
    }

    expect(GRAPH_THEMES.atelier.isDark).toBe(false)
    expect(GRAPH_THEMES.atelier.canvas.background).toBe('#F7F3EC')
    expect(GRAPH_THEMES.studio.isDark).toBe(false)
    expect(GRAPH_THEMES.studio.canvas.background).toBe('#F7F9FB')
    expect(GRAPH_THEMES.obsidian.isDark).toBe(true)
    expect(GRAPH_THEMES.obsidian.canvas.background).toBe('#0F1418')
    expect(GRAPH_THEMES.obsidian.card.background).toBe('#182128')
    expect(GRAPH_THEMES.obsidian.canvas.ambientGlow).toBeTruthy()
  })

  it('localizes theme labels between zh-CN and en', () => {
    const previous = getLocale()
    try {
      setLocale('zh-CN')
      expect(GRAPH_THEMES.atelier.label).toBe('典藏谱牒')
      expect(GRAPH_THEMES.studio.label).toBe('极简现代')
      expect(GRAPH_THEMES.obsidian.label).toBe('暗夜星图')

      setLocale('en')
      expect(GRAPH_THEMES.atelier.label).toBe('Archival Atelier')
      expect(GRAPH_THEMES.studio.label).toBe('Modern Studio')
      expect(GRAPH_THEMES.obsidian.label).toBe('Obsidian Starlight')
    } finally {
      setLocale(previous)
    }
  })

  it('computes person monograms and deterministic branch accent colors', () => {
    expect(personMonogram('林晨')).toBe('林')
    expect(personMonogram('  张三丰  ')).toBe('张')
    expect(personMonogram('Ada Lovelace')).toBe('AL')
    expect(personMonogram('alice')).toBe('A')
    expect(personMonogram('   ')).toBe('?')

    const lin1 = branchAccentColor('person-1', '林', 'studio')
    const lin2 = branchAccentColor('person-2', '林', 'studio')
    expect(lin1).toBe(lin2)
    expect(GRAPH_THEMES.studio.branchPalette).toContain(lin1)

    const fallback1 = branchAccentColor('person-alpha', undefined, 'obsidian')
    const fallback2 = branchAccentColor('person-alpha', '', 'obsidian')
    expect(fallback1).toBe(fallback2)
    expect(GRAPH_THEMES.obsidian.branchPalette).toContain(fallback1)
  })
})
