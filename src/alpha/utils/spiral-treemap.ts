/**
 * PIA Terminal - Spiral Treemap Layout Engine
 * Generates an inward spiral treemap layout replicating TradingView's market heatmap.
 * ponytail: Pure geometric partition algorithm; upgrade to WebGL canvas for >10,000 micro-nodes.
 */

export interface HeatmapItem {
  symbol: string
  name: string
  category: 'crypto' | 'forex' | 'metals' | 'stocks_idx' | 'stocks_us' | 'stocks_asia' | 'indices' | 'commodities' | string
  value: number // Weight/Market Cap/Volume
  change24hPercent?: number // e.g. -20.33, +4.5
  price?: number
  volume24h?: number
  marketCap?: number
  currency?: string
}

export interface TreemapNode extends HeatmapItem {
  x: number
  y: number
  width: number
  height: number
  depth: number
}

export interface TreemapRect {
  x: number
  y: number
  width: number
  height: number
}

export const HIGHCHARTS_HEATMAP_COLOR_STOPS: Array<[number, string]> = [
  [-4, '#990000'],
  [-3, '#b30000'],
  [-2, '#d61616'],
  [-1, '#e52b2b'],
  [-0.1, '#9b3333'],
  [0, '#2a2e39'],
  [0.1, '#276d42'],
  [1, '#2a9e48'],
  [2, '#238b3c'],
  [3, '#29a329'],
  [4, '#29a329']
]

/**
 * Returns color mapping inspired by Marketcalls Highcharts Heatmap
 * [-4% to +4%] scale with vibrant crimson-to-emerald gradient stops.
 */
export function getHighchartsHeatmapColor(changePercent: number): {
  bg: string
  text: string
  border: string
} {
  if (changePercent <= -3.5) return { bg: '#990000', text: '#ffffff', border: '#121212' }
  if (changePercent <= -2.5) return { bg: '#b30000', text: '#ffffff', border: '#121212' }
  if (changePercent <= -1.5) return { bg: '#d61616', text: '#ffffff', border: '#121212' }
  if (changePercent <= -0.5) return { bg: '#e52b2b', text: '#ffffff', border: '#121212' }
  if (changePercent < 0) return { bg: '#9b3333', text: '#ffffff', border: '#121212' }
  if (changePercent === 0) return { bg: '#2a2e39', text: '#d1d4dc', border: '#121212' }
  if (changePercent < 0.5) return { bg: '#276d42', text: '#ffffff', border: '#121212' }
  if (changePercent < 1.5) return { bg: '#2a9e48', text: '#ffffff', border: '#121212' }
  if (changePercent < 2.5) return { bg: '#238b3c', text: '#ffffff', border: '#121212' }
  return { bg: '#29a329', text: '#ffffff', border: '#121212' }
}

/**
 * Returns TradingView-authentic color based on 24h percentage change.
 * Deep crimson/burgundy for bloodbath days, emerald/mint for bullish, dark slate for neutral.
 */
export function getHeatmapColor(changePercent: number): {
  bg: string
  text: string
  border: string
} {
  if (changePercent <= -25) {
    return { bg: '#8b1414', text: '#ffffff', border: '#131722' }
  }
  if (changePercent <= -15) {
    return { bg: '#ab1e1e', text: '#ffffff', border: '#131722' }
  }
  if (changePercent <= -8) {
    return { bg: '#c82828', text: '#ffffff', border: '#131722' }
  }
  if (changePercent <= -3) {
    return { bg: '#e03e3e', text: '#ffffff', border: '#131722' }
  }
  if (changePercent < -0.05) {
    return { bg: '#ea5555', text: '#ffffff', border: '#131722' }
  }
  if (changePercent <= 0.05) {
    return { bg: '#2a2e39', text: '#d1d4dc', border: '#131722' }
  }
  if (changePercent < 3) {
    return { bg: '#26a69a', text: '#ffffff', border: '#131722' }
  }
  if (changePercent < 8) {
    return { bg: '#10b981', text: '#ffffff', border: '#131722' }
  }
  if (changePercent < 15) {
    return { bg: '#089981', text: '#ffffff', border: '#131722' }
  }
  return { bg: '#057b68', text: '#ffffff', border: '#131722' }
}

/**
 * Computes a Recursive Inward Spiral Treemap layout matching TradingView's iconic heatmap.
 * Alternates between left vertical strips and top horizontal strips, spiraling down-right.
 */
export function computeSpiralTreemap(
  items: HeatmapItem[],
  containerWidth: number,
  containerHeight: number
): TreemapNode[] {
  if (!items.length || containerWidth <= 0 || containerHeight <= 0) return []
  const sorted = [...items].filter((item) => item.value > 0)
    .sort((a, b) => b.value - a.value || a.symbol.localeCompare(b.symbol))
  const nodes: TreemapNode[] = []
  const rect: TreemapRect = { x: 0, y: 0, width: containerWidth, height: containerHeight }
  let index = 0
  let turn = 0
  while (index < sorted.length && rect.width > 0 && rect.height > 0) {
    if (sorted.length - index <= 8 || Math.min(rect.width, rect.height) < 48) {
      nodes.push(...computeSquarifiedTreemap(sorted.slice(index), rect.width, rect.height)
        .map((node) => ({ ...node, x: node.x + rect.x, y: node.y + rect.y, depth: turn })))
      break
    }
    const vertical = turn % 2 === 0
    const span = vertical ? rect.height : rect.width
    const remainingWeight = sorted.slice(index).reduce((sum, item) => sum + item.value, 0)
    // Fill a short strip before turning clockwise. More small tiles occupy later strips.
    let count = 1
    while (count < 6 && index + count < sorted.length - 8) {
      const weight = sorted.slice(index, index + count).reduce((sum, item) => sum + item.value, 0)
      const thickness = (weight / remainingWeight) * (vertical ? rect.width : rect.height)
      if (span * (sorted[index + count - 1].value / weight) <= thickness * 1.5) break
      count++
    }
    const strip = sorted.slice(index, index + count)
    const weight = strip.reduce((sum, item) => sum + item.value, 0)
    const thickness = (weight / remainingWeight) * (vertical ? rect.width : rect.height)
    let offset = 0
    strip.forEach((item, i) => {
      const length = i === strip.length - 1 ? span - offset : span * item.value / weight
      const x = turn % 4 === 0 ? rect.x : turn % 4 === 2 ? rect.x + rect.width - thickness :
        turn % 4 === 1 ? rect.x + offset : rect.x + rect.width - offset - length
      const y = turn % 4 === 1 ? rect.y : turn % 4 === 3 ? rect.y + rect.height - thickness :
        turn % 4 === 0 ? rect.y + offset : rect.y + rect.height - offset - length
      nodes.push({ ...item, x, y, width: vertical ? thickness : length,
        height: vertical ? length : thickness, depth: turn })
      offset += length
    })
    if (turn % 4 === 0) { rect.x += thickness; rect.width -= thickness }
    else if (turn % 4 === 1) { rect.y += thickness; rect.height -= thickness }
    else if (turn % 4 === 2) rect.width -= thickness
    else rect.height -= thickness
    index += count
    turn++
  }
  return nodes
}

/**
 * Fills the remaining tail area (dense spiral micro-grid) into equalized rows and columns.
 */
function tileGrid(items: HeatmapItem[], rect: TreemapRect, depth: number): TreemapNode[] {
  if (items.length === 0 || rect.width <= 0 || rect.height <= 0) return []

  const total = items.length
  const aspect = rect.width / Math.max(1, rect.height)
  const cols = Math.max(1, Math.min(total, Math.round(Math.sqrt(total * aspect))))
  const rows = Math.ceil(total / cols)

  const cellWidth = rect.width / cols
  const cellHeight = rect.height / rows

  const result: TreemapNode[] = []

  for (let idx = 0; idx < total; idx++) {
    const col = idx % cols
    const row = Math.floor(idx / cols)
    const isLastCol = col === cols - 1
    const isLastRow = row === rows - 1

    const x = rect.x + col * cellWidth
    const y = rect.y + row * cellHeight
    const w = isLastCol ? rect.x + rect.width - x : cellWidth
    const h = isLastRow ? rect.y + rect.height - y : cellHeight

    result.push({
      ...items[idx],
      x: Math.round(x),
      y: Math.round(y),
      width: Math.max(2, Math.round(w)),
      height: Math.max(2, Math.round(h)),
      depth
    })
  }

  return result
}

/**
 * Computes a standard Squarified Treemap layout (Bruls, Huizing, van Wijk algorithm).
 * Replicates Highcharts treemap squarified layout where aspect ratios are kept as close to 1 as possible.
 */
export function computeSquarifiedTreemap(
  items: HeatmapItem[],
  containerWidth: number,
  containerHeight: number
): TreemapNode[] {
  if (!items || items.length === 0 || containerWidth <= 0 || containerHeight <= 0) {
    return []
  }

  const validItems = items.filter((it) => (it.value || 0) > 0)
  if (validItems.length === 0) return []

  const sorted = [...validItems].sort((a, b) => (b.value || 0) - (a.value || 0))
  const totalValue = sorted.reduce((sum, it) => sum + (it.value || 1), 0)
  const totalArea = containerWidth * containerHeight

  // Map each item to its scaled area
  const scaledItems = sorted.map((it) => ({
    item: it,
    area: ((it.value || 1) / totalValue) * totalArea
  }))

  const nodes: TreemapNode[] = []
  let remainingRect: TreemapRect = {
    x: 0,
    y: 0,
    width: containerWidth,
    height: containerHeight
  }

  const worstRatio = (row: typeof scaledItems, length: number): number => {
    if (row.length === 0 || length <= 0) return Infinity
    const s = row.reduce((sum, r) => sum + r.area, 0)
    if (s <= 0) return Infinity
    let worst = 0
    const lSq = length * length
    const sSq = s * s
    for (const r of row) {
      const area = Math.max(0.0001, r.area)
      const ratio = Math.max((lSq * area) / sSq, sSq / (lSq * area))
      if (ratio > worst) worst = ratio
    }
    return worst
  }

  const layoutRow = (row: typeof scaledItems, rect: TreemapRect): TreemapRect => {
    if (row.length === 0) return rect
    const isHorizontal = rect.width <= rect.height
    const s = row.reduce((sum, r) => sum + r.area, 0)
    const length = isHorizontal ? rect.width : rect.height
    const thickness = length > 0 ? s / length : 0

    if (isHorizontal) {
      let curX = rect.x
      for (let i = 0; i < row.length; i++) {
        const isLast = i === row.length - 1
        const w = isLast ? rect.x + rect.width - curX : row[i].area / thickness
        nodes.push({
          ...row[i].item,
          x: Math.round(curX),
          y: Math.round(rect.y),
          width: Math.max(1, Math.round(w)),
          height: Math.max(1, Math.round(thickness)),
          depth: 0
        })
        curX += w
      }
      return {
        x: rect.x,
        y: rect.y + thickness,
        width: rect.width,
        height: Math.max(0, rect.height - thickness)
      }
    } else {
      let curY = rect.y
      for (let i = 0; i < row.length; i++) {
        const isLast = i === row.length - 1
        const h = isLast ? rect.y + rect.height - curY : row[i].area / thickness
        nodes.push({
          ...row[i].item,
          x: Math.round(rect.x),
          y: Math.round(curY),
          width: Math.max(1, Math.round(thickness)),
          height: Math.max(1, Math.round(h)),
          depth: 0
        })
        curY += h
      }
      return {
        x: rect.x + thickness,
        y: rect.y,
        width: Math.max(0, rect.width - thickness),
        height: rect.height
      }
    }
  }

  let currentRow: typeof scaledItems = []

  for (const item of scaledItems) {
    const side = Math.min(remainingRect.width, remainingRect.height)
    if (currentRow.length === 0) {
      currentRow.push(item)
    } else {
      const currentWorst = worstRatio(currentRow, side)
      const nextWorst = worstRatio([...currentRow, item], side)
      if (nextWorst <= currentWorst) {
        currentRow.push(item)
      } else {
        remainingRect = layoutRow(currentRow, remainingRect)
        currentRow = [item]
      }
    }
  }

  if (currentRow.length > 0) {
    layoutRow(currentRow, remainingRect)
  }

  return nodes
}
