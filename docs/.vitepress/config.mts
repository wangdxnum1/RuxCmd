import { defineConfig } from 'vitepress'

const REPO = 'https://github.com/wangdxnum1/RuxCmd'
const blob = (path) => `${REPO}/blob/main/${path}`

export default defineConfig({
  title: 'RuxCmd',
  description: 'Linux-style command-line tools for Windows',
  base: '/RuxCmd/',
  head: [['link', { rel: 'icon', href: `${REPO}/favicon.ico` }]],
  srcExclude: ['archive/**', 'ps/**', 'superpowers/**', 'command-review-*.md'],
  ignoreDeadLinks: true,
  themeConfig: {
    nav: [
      { text: '🏠', link: '/', ariaLabel: 'English home' },
      { text: '🇨🇳', link: '/index-zh', ariaLabel: '中文首页' },
      { text: 'GitHub', link: REPO },
      { text: 'Download', link: `${REPO}/releases` }
    ],
    sidebar: [
      {
        text: 'Guides',
        items: [
          { text: 'Home (EN)', link: '/' },
          { text: '首页 (中文)', link: '/index-zh' },
          { text: 'Compatibility table', link: '/compatibility' },
          { text: '兼容性表', link: '/compatibility-zh' },
          { text: 'Installer / shims', link: '/file-batch-usage' }
        ]
      },
      {
        text: 'Project',
        items: [
          { text: 'Iteration status', link: '/iteration-status' },
          { text: 'Roadmap', link: '/roadmap' },
          { text: '路线图', link: '/roadmap-zh' },
          { text: 'Infrastructure progress', link: '/infrastructure-progress' },
          { text: 'Project assessment', link: '/project-assessment' }
        ]
      },
      {
        text: 'Development',
        items: [
          { text: 'Development and building', link: '/development' },
          { text: '构建与开发', link: '/development-zh' },
          { text: 'Script usage', link: '/scripts/README' },
          { text: '脚本说明', link: '/scripts/README-zh' },
          { text: 'Behavior-difference feedback', link: '/feedback-to-difftest' },
          { text: '行为差异反馈', link: '/feedback-to-difftest-zh' }
        ]
      },
      {
        text: 'Desktop',
        items: [
          { text: 'Desktop design', link: '/desktop-design' },
          { text: '桌面版设计', link: '/desktop-design-zh' },
          { text: 'Installer design', link: '/installer-design-zh' },
          { text: 'Code signing plan', link: '/desktop-signing' },
          { text: '代码签名方案', link: '/desktop-signing-zh' }
        ]
      }
    ],
    outline: { level: [2, 3] },
    socialLinks: [{ icon: 'github', link: REPO }],
    editLink: {
      pattern: `${REPO}/edit/main/docs/:path`,
      text: 'Edit this page on GitHub'
    },
    lastUpdated: { text: 'Last updated' },
    search: { provider: 'local' }
  }
})

// Exposed so a docs-link lint script can reuse the mapping if needed.
export const externalLinks = { blob }
