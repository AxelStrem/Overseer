// highlight.js with the languages this page colours, a part of the page of its own: shared.js
// fetches it when a text first holds a block of code to colour. A language added here is added to
// `CODE_LANGUAGES` there, which says what is worth fetching it for.
import hljs from 'highlight.js/lib/core'
import bashLanguage from 'highlight.js/lib/languages/bash'
import cLanguage from 'highlight.js/lib/languages/c'
import cppLanguage from 'highlight.js/lib/languages/cpp'
import csharpLanguage from 'highlight.js/lib/languages/csharp'
import cssLanguage from 'highlight.js/lib/languages/css'
import diffLanguage from 'highlight.js/lib/languages/diff'
import glslLanguage from 'highlight.js/lib/languages/glsl'
import iniLanguage from 'highlight.js/lib/languages/ini'
import javascriptLanguage from 'highlight.js/lib/languages/javascript'
import jsonLanguage from 'highlight.js/lib/languages/json'
import markdownLanguage from 'highlight.js/lib/languages/markdown'
import plaintextLanguage from 'highlight.js/lib/languages/plaintext'
import powershellLanguage from 'highlight.js/lib/languages/powershell'
import pythonLanguage from 'highlight.js/lib/languages/python'
import rustLanguage from 'highlight.js/lib/languages/rust'
import sqlLanguage from 'highlight.js/lib/languages/sql'
import typescriptLanguage from 'highlight.js/lib/languages/typescript'
import xmlLanguage from 'highlight.js/lib/languages/xml'
import yamlLanguage from 'highlight.js/lib/languages/yaml'

for (const [name, language] of Object.entries({
    bash: bashLanguage, c: cLanguage, cpp: cppLanguage, csharp: csharpLanguage, css: cssLanguage,
    diff: diffLanguage, glsl: glslLanguage, ini: iniLanguage, javascript: javascriptLanguage,
    json: jsonLanguage, markdown: markdownLanguage, plaintext: plaintextLanguage,
    powershell: powershellLanguage, python: pythonLanguage, rust: rustLanguage, sql: sqlLanguage,
    typescript: typescriptLanguage, xml: xmlLanguage, yaml: yamlLanguage,
})) hljs.registerLanguage(name, language)

/// The names a fence may give a language by: each one's own, and its aliases.
export const languageNames = () =>
    hljs.listLanguages().flatMap((name) => [name, ...(hljs.getLanguage(name).aliases || [])])

/// Code as the HTML that colours it, as `lang`, or as what it looks most like without one.
export const colouredCode = (text, lang) => lang
    ? hljs.highlight(text, { language: lang, ignoreIllegals: true }).value
    : hljs.highlightAuto(text).value
