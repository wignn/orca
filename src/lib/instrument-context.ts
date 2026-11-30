import type { PriceAlert } from '../shared/types';

export function alertsForSymbol(alerts: PriceAlert[], symbol: string | null): PriceAlert[] {
  return symbol ? alerts.filter((alert) => alert.symbol === symbol) : [];
}

export function validateAlertInput(symbol: string, targetPrice: number, direction: string): boolean {
  return Boolean(symbol.trim()) && Number.isFinite(targetPrice) && targetPrice > 0 &&
    ['above', 'below', 'cross'].includes(direction);
}
