import { expect, test } from 'bun:test';
import { decodeUsLiquidity, formatLiquidityUsd } from '../src/lib/us-liquidity';

test('provider shows the published score and uses the observation date', () => {
  const data = decodeUsLiquidity({provider:{score:41,label:'Neutral',net_liquidity:5.83,trend:.084,updated:'2026-11-28',history:[{date:'2026-11-25',net:5.83}],components:[
    {series:'WALCL',value:6.732,date:'2026-11-25',unit:'T'}, {series:'WTREGEN',value:.902,date:'2026-11-25',unit:'T'}, {series:'RRPONTSYD',value:.00035,date:'2026-11-27',unit:'T'}]}});
  expect(data).toMatchObject({source:'provider',asOf:'2026-11-25',score:41,label:'Neutral',net:5.83,trend:.084,rrp:.00035});
  expect(formatLiquidityUsd(data.rrp)).toBe('$0.35B');
});

test('FRED fallback aligns component dates, converts units and does not invent a provider score', () => {
  const csv = {WALCL:'observation_date,WALCL\n2026-10-28,6600000\n2026-11-25,6700000\n2026-11-26,.',WTREGEN:'observation_date,WTREGEN\n2026-10-28,900000\n2026-11-25,920000',RRPONTSYD:'observation_date,RRPONTSYD\n2026-10-28,1\n2026-11-24,2\n2026-11-25,.\n2026-11-27,99'};
  const data = decodeUsLiquidity({csv});
  expect(data).toMatchObject({source:'fred',asOf:'2026-11-25',score:null,label:null,rrp:.002});
  expect(data.net).toBeCloseTo(5.778, 8);
  expect(data.trend).toBeCloseTo(.079, 8);
});

test('a failed RRP series cannot erase available components or imply zero repo', () => {
  const data = decodeUsLiquidity({csv: {WALCL:'observation_date,WALCL\n2026-11-25,6732044', WTREGEN:'observation_date,WTREGEN\n2026-11-25,902038'}});
  expect(data).toMatchObject({source:'fred',asOf:'2026-11-25',fed:6.732044,tga:.902038,rrp:null,net:null,trend:null,score:null});
});

test('old RRP readings are not used to calculate the current net', () => {
  const data = decodeUsLiquidity({csv: {WALCL:'observation_date,WALCL\n2026-11-25,6732044', WTREGEN:'observation_date,WTREGEN\n2026-11-25,902038', RRPONTSYD:'observation_date,RRPONTSYD\n2026-11-10,2'}});
  expect(data).toMatchObject({rrp:null,net:null});
});

test('missing or invalid input is not displayed as zero or live', () => {
  expect(() => decodeUsLiquidity({provider:{score:123,net_liquidity:0}})).toThrow();
  expect(() => decodeUsLiquidity({csv:{WALCL:'<html>', WTREGEN:'', RRPONTSYD:''}})).toThrow();
});
