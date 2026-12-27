// The sites whose links can start a video at a second, each in its own way.

function asHours(seconds) {
  const [hours, minutes] = [Math.floor(seconds / 3600), Math.floor((seconds % 3600) / 60)];
  return `${hours}h${minutes}m${seconds % 60}s`;
}

const inQuery = (name, words) => (url, seconds) => url.searchParams.set(name, words(seconds));

const SITES = [
  {
    hosts: ["www.youtube.com", "m.youtube.com"],
    path: /^\/watch$/,
    start: inQuery("t", seconds => `${seconds}s`),
  },
  {
    hosts: ["vimeo.com"],
    path: /^\/\d+/,
    start: (url, seconds) => {
      url.hash = `t=${seconds}s`;
    },
  },
  { hosts: ["www.dailymotion.com"], path: /^\/video\//, start: inQuery("start", String) },
  { hosts: ["www.twitch.tv", "m.twitch.tv"], path: /^\/videos\/\d+/, start: inQuery("t", asHours) },
  { hosts: ["www.bilibili.com"], path: /^\/video\//, start: inQuery("t", String) },
];

const siteOf = ({ hostname, pathname }) =>
  SITES.find(site => site.hosts.includes(hostname) && site.path.test(pathname));

export const isVideoPage = address => Boolean(siteOf(new URL(address)));

// second: where the video is, or null when that isn't known. Then the link starts where it did.
export function videoAt(address, second) {
  const url = new URL(address);
  if (Number.isInteger(second) && second > 0) {
    siteOf(url)?.start(url, second);
  }
  return url.href;
}
