const https = require('https');
const http = require('http');
const vm = require('vm');

const USER_AGENT = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';

let cachedCookie = '';
let cookieExpiry = 0;

function httpRequest(url, options = {}) {
  return new Promise((resolve, reject) => {
    const parsed = new URL(url);
    const reqHeaders = {
      'User-Agent': USER_AGENT,
      'Accept': options.accept || 'application/json, text/html, */*',
      'Accept-Language': 'en-US,en;q=0.9',
      ...(options.headers || {})
    };

    const req = https.request(parsed, {
      method: options.method || 'GET',
      headers: reqHeaders,
      timeout: 10000,
    }, (res) => {
      let data = '';
      res.on('data', chunk => data += chunk);
      res.on('end', () => resolve({
        status: res.statusCode,
        headers: res.headers,
        body: data
      }));
    });

    req.on('timeout', () => { req.destroy(new Error('Request timeout')); });
    req.on('error', reject);
    if (options.body) req.write(options.body);
    req.end();
  });
}

async function solveImunifyChallenge(initialHtml, initialUrl) {
  const dom = {
    window: {
      addEventListener: (e, fn) => fn(),
      location: { reload: () => {} },
      navigator: {
        userAgent: USER_AGENT,
        language: 'en-US',
        languages: ['en-US', 'en'],
        plugins: [{ name: 'PDF Viewer' }],
        mimeTypes: [{ type: 'application/pdf' }],
        webdriver: undefined,
        appVersion: '5.0 (Windows NT 10.0; Win64; x64)'
      },
      document: {
        addEventListener: (e, fn) => fn(),
        getElementById: () => ({ appendChild: () => {} }),
        createElement: () => {
          const el = {
            attrs: {},
            setAttribute: (k, v) => el.attrs[k] = v,
            appendChild: (c) => {
              if (c.name && c.value !== undefined) formParams[c.name] = c.value;
            },
            submit: () => { formAction = el.action; }
          };
          return el;
        }
      },
      setTimeout: (fn) => fn(),
      XMLHttpRequest: function() {},
      URLSearchParams: function() {
        this.params = {};
        this.append = (k, v) => this.params[k] = v;
        this.toString = () => Object.entries(this.params).map(([k,v]) => k + '=' + encodeURIComponent(v)).join('&');
      }
    }
  };
  dom.window.window = dom.window;
  dom.window.document.defaultView = dom.window;

  let formAction = '';
  let formParams = {};

  const scriptMatches = initialHtml.match(/<script nonce="[^"]*">([\s\S]*?)<\/script>/g);
  if (!scriptMatches) throw new Error('No challenge script in HTML');
  const code = scriptMatches.find(s => s.includes('gboxn5t5pkfe')).replace(/<\/?script[^>]*>/g, '');

  vm.createContext(dom.window);
  vm.runInContext(code, dom.window);

  const challengeUrl = new URL(formAction, 'https://feargreedchart.com');
  for (const [k, v] of Object.entries(formParams)) {
    challengeUrl.searchParams.set(k, v);
  }

  const solved = await httpRequest(challengeUrl.toString(), {
    headers: { 'Referer': initialUrl }
  });

  const rawCookie = solved.headers['set-cookie']
    ? solved.headers['set-cookie'].map(c => c.split(';')[0]).join('; ')
    : '';

  if (!rawCookie.includes('wssplashchk')) {
    throw new Error('Failed to obtain wssplashchk cookie from challenge');
  }

  cachedCookie = rawCookie;
  cookieExpiry = Date.now() + 50 * 60 * 1000; // 50 minutes valid
  return cachedCookie;
}

async function fetchWithChallenge(action) {
  const url = `https://feargreedchart.com/api/?action=${action}`;

  // If we have a cached cookie, try directly with it
  if (cachedCookie && Date.now() < cookieExpiry) {
    try {
      const res = await httpRequest(url, {
        headers: { 'Cookie': cachedCookie, 'Accept': 'application/json' }
      });
      if (res.status === 200 && !res.body.includes('gboxn5t5pkfe')) {
        return JSON.parse(res.body);
      }
    } catch {
      cachedCookie = '';
    }
  }

  // Initial fetch with browser headers to get the challenge
  const initial = await httpRequest(url, {
    accept: 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8'
  });

  if (initial.body.includes('gboxn5t5pkfe')) {
    await solveImunifyChallenge(initial.body, url);
    const finalRes = await httpRequest(url, {
      headers: { 'Cookie': cachedCookie, 'Accept': 'application/json' }
    });
    return JSON.parse(finalRes.body);
  } else {
    return JSON.parse(initial.body);
  }
}

// CLI usage: node feargreed-service.cjs all | liquidity
const action = process.argv[2] || 'all';
fetchWithChallenge(action)
  .then(data => {
    process.stdout.write(JSON.stringify(data));
  })
  .catch(err => {
    process.stderr.write(String(err));
    process.exit(1);
  });
