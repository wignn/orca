import { expect, test } from 'bun:test';
import { decodeCryptoSentiment, decodeMarketSentiment, updateSentimentFeed } from '../src/lib/fear-greed';

const crypto = { score: 22, classification: 'Extreme Fear', timestamp: '2025-12-04 00:00:00 UTC' };
const market = { score: 70, ts: 1764806400, components: [null, {name: 'Momentum', val: 63}, {name: 'Bad', val: 102}] };

test('crypto keeps its provider classification and UTC timestamp', () => {
  expect(decodeCryptoSentiment(crypto)).toEqual({ score: 22, label: 'Extreme Fear', timestamp: 1764806400000 });
});

test('crypto rejects invalid dates and out-of-range or nonnumeric scores', () => {
  for (const value of [{...crypto, timestamp: '2025-02-30 00:00:00 UTC'}, {...crypto, timestamp: 'bad'}, {...crypto, score: 103}, {...crypto, score: '22'}]) {
    expect(() => decodeCryptoSentiment(value)).toThrow();
  }
});

test('market normalizes seconds and discards invalid component entries', () => {
  expect(decodeMarketSentiment(market)).toEqual({score: 70, timestamp: 1764806400000, components: [{name: 'Momentum', val: 63}]});
  expect(() => decodeMarketSentiment('<!DOCTYPE html>')).toThrow();
});

test('market HTML failure cannot hide a successful crypto update', () => {
  const failed = updateSentimentFeed({state:'loading'}, {status:'rejected', reason:'Market source returned HTML.'});
  const available = updateSentimentFeed({state:'loading'}, {status:'fulfilled', value:decodeCryptoSentiment(crypto)});
  expect(failed).toEqual({state:'unavailable', error:'Market source returned HTML.'});
  expect(available).toMatchObject({state:'ready', value:{score:22}});
});

test('a temporary provider outage preserves only its own last valid observation', () => {
  const value = decodeMarketSentiment(market);
  expect(updateSentimentFeed({state:'ready', value}, {status:'rejected', reason:new Error('Offline')})).toEqual({state:'stale', value, error:'Offline'});
  expect(updateSentimentFeed({state:'loading'}, {status:'rejected', reason:'Offline'})).toEqual({state:'unavailable', error:'Offline'});
});
