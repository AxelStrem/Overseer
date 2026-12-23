import { describe, it, expect, beforeEach, vi } from 'vitest'

// A button on a coloured div used to be exactly the colour of the div.
//
// `background-color` used to be copied down the tree, so a button inside a coloured container was
// handed that colour - and the renderer then applied it as though the button had asked for it.
// The result was a button the same shade as the thing it sat on, findable only by hovering. The
// colour stays on the container now, and the page tells the button what it sits on.
//
// It is brightened now, with hover brighter again and press darker, so it reads as a raised
// thing that answers being pressed. A document that states a colour still gets that colour,
// and all three can be stated.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerRenderer } from '../src/renderer.js'

function setupDOM() {
  document.body.innerHTML = `
    <div id="app"><div id="tab-container"></div><div id="content-display"></div>
      <div id="status-bar"><span id="status-message"></span><span id="status-info"></span>
        <span id="file-path"></span></div>
      <div id="welcome-screen" class="screen"></div><div id="editor-screen" class="screen"></div>
      <div id="error-screen" class="screen"></div><div id="error-message"></div></div>`
}

const node = (name, type, params, children = []) => ({
  name, node_type: type, parameters: params, children,
  is_hierarchy_transparent: false, param_order: [], authored_dash: false,
})

/// A coloured container with a button in it.
const aDocumentWhere = (buttonParams = {}, containerColour = '#204080') => {
  const params = { label: { String: 'Press' }, ...buttonParams }
  return [
    node('root', 'tab', { label: { String: 'T' } }, [
      node('panel', 'div', { 'background-color': { String: containerColour } }, [
        node('go', 'button', params),
      ]),
    ]),
  ]
}

const theButton = () => document.querySelector('.overseer-button')

const drawn = (doc) => {
  const renderer = new OverseerRenderer()
  window.app = { currentDocument: doc, renderer }
  renderer.renderDocument(doc)
  return theButton()
}

describe('a button stands out from what it sits on', () => {
  beforeEach(() => { setupDOM() })

  it('is brighter than the colour it was handed', () => {
    const button = drawn(aDocumentWhere())
    const its = button.style.getPropertyValue('--overseer-button-bg')
    expect(its, 'the button was given no colour of its own').toBeTruthy()
    expect(its, 'it kept the colour it was handed').not.toBe('#204080')
  })

  it('gets brighter again for hover and darker for press', () => {
    const button = drawn(aDocumentWhere())
    const base = button.style.getPropertyValue('--overseer-button-bg')
    const hover = button.style.getPropertyValue('--overseer-button-hover')
    const press = button.style.getPropertyValue('--overseer-button-press')
    const brightness = (c) => {
      const [r, g, b] = c.match(/[0-9.]+/g).slice(0, 3).map(Number)
      return 0.299 * r + 0.587 * g + 0.114 * b
    }
    expect(hover).toBeTruthy()
    expect(press).toBeTruthy()
    expect(brightness(hover)).toBeGreaterThan(brightness(base))
    expect(brightness(press)).toBeLessThan(brightness(base))
  })

  it('leaves its colour to the stylesheet, so hover and press can change it', () => {
    // An inline background outranks `:hover` and `:active` in the stylesheet, which then never
    // showed the colours worked out for them.
    expect(drawn(aDocumentWhere()).style.backgroundColor).toBe('')
    setupDOM()
    expect(drawn(aDocumentWhere({ 'background-color': { String: '#c0392b' } }, '#204080'))
      .style.backgroundColor).toBe('')
  })

  it('stays see-through on something that shows what is behind it, and still answers hover', () => {
    // A project row is tinted only when much of it is done, and says `inherit` the rest of the
    // time - which used to land on the button inline, where no hover colour could reach it.
    const button = drawn(aDocumentWhere({}, 'inherit'))
    expect(button.style.backgroundColor).toBe('')
    expect(button.style.getPropertyValue('--overseer-button-bg')).toBe('transparent')
    expect(button.style.getPropertyValue('--overseer-button-hover')).toMatch(/currentColor/)
    expect(button.style.getPropertyValue('--overseer-button-press')).toMatch(/currentColor/)
  })

  it('keeps a colour the document states for the button itself', () => {
    // Saying it is the point of saying it, so nothing is derived over the top.
    const doc = aDocumentWhere({ 'background-color': { String: '#c0392b' } }, '#204080')
    const button = drawn(doc)
    expect(button.style.getPropertyValue('--overseer-button-bg')).toBe('#c0392b')
  })

  it('takes a hover and a press the document states', () => {
    const doc = aDocumentWhere({
      'hover-color': { String: '#00ff00' },
      'press-color': { String: '#ff0000' },
    })
    const button = drawn(doc)
    expect(button.style.getPropertyValue('--overseer-button-hover')).toBe('#00ff00')
    expect(button.style.getPropertyValue('--overseer-button-press')).toBe('#ff0000')
  })

  it('puts dark text on a light button and light text on a dark one', () => {
    // Making it visible is the point; making its label invisible instead would not be a fix.
    const onDark = drawn(aDocumentWhere({}, '#101820'))
    expect(onDark.style.color).toBe('rgb(255, 255, 255)')

    setupDOM()
    const onLight = drawn(aDocumentWhere({}, '#f5e6a8'))
    expect(onLight.style.color).toBe('rgb(26, 26, 26)')
  })

  it('takes the text around it on a tint the page shows through', () => {
    // What such a tint makes is the page's to say - brown on a dark one, peach on a light one -
    // and the look can change with nothing drawn again, so no shade picked here holds.
    for (const tint of ['#d9770640', '#2563eb40']) {
      setupDOM()
      expect(drawn(aDocumentWhere({}, tint)).style.color, `on ${tint}`).toBe('inherit')
      setupDOM()
      const itsOwn = drawn(aDocumentWhere({ 'background-color': { String: tint } }, 'inherit'))
      expect(itsOwn.style.color, `painted ${tint} itself`).toBe('inherit')
    }
  })

  it('picks its own text on a tint that hides nearly all of the page', () => {
    expect(drawn(aDocumentWhere({}, '#2563ebf0')).style.color).toBe('rgb(255, 255, 255)')
    setupDOM()
    expect(drawn(aDocumentWhere({}, '#fde68af0')).style.color).toBe('rgb(26, 26, 26)')
  })

  it('counts an opaque colour under its own tint as what shows through it', () => {
    const button = drawn(aDocumentWhere({ 'background-color': { String: '#2563eb40' } }, '#f5e6a8'))
    expect(button.style.color).toBe('rgb(26, 26, 26)')
  })

  it('takes the text around it where it shows what is behind it', () => {
    for (const through of ['inherit', 'transparent']) {
      setupDOM()
      expect(drawn(aDocumentWhere({}, through)).style.color, `on ${through}`).toBe('inherit')
    }
  })

  it('keeps a stated text colour on a tint, and where it shows what is behind it', () => {
    for (const behind of ['#d9770640', 'inherit']) {
      setupDOM()
      const button = drawn(aDocumentWhere({ 'font-color': { String: '#123456' } }, behind))
      expect(button.style.color, `on ${behind}`).toBe('rgb(18, 52, 86)')
    }
  })

  it('leaves the text colour alone when the document states one', () => {
    const button = drawn(aDocumentWhere({ 'font-color': { String: '#123456' } }))
    expect(button.style.color).not.toBe('rgb(255, 255, 255)')
  })

  it('keeps the text colour a list entry\'s template states for it', () => {
    // An entry's template marks every parameter it states `_template_`, the button's own
    // colour among them. The talk button on a coloured tracker row was once drawn white over
    // its grey, taken for a colour handed down.
    const button = drawn(aDocumentWhere({
      'font-color': { String: '#6b7280' },
      '_template_font-color': { String: '#6b7280' },
    }))
    expect(button.style.color).toBe('rgb(107, 114, 128)')
  })

  it('keeps the background a list entry\'s template states for it', () => {
    const doc = aDocumentWhere({
      'background-color': { String: '#c0392b' },
      '_template_background-color': { String: '#c0392b' },
    }, '#204080')
    expect(drawn(doc).style.getPropertyValue('--overseer-button-bg')).toBe('#c0392b')
  })

  it('leaves a button on nothing to the stylesheet', () => {
    // No colour anywhere to derive from. Inventing one would be worse than the stylesheet's.
    const doc = [
      node('root', 'tab', { label: { String: 'T' } }, [
        node('go', 'button', { label: { String: 'Press' } }),
      ]),
    ]
    const button = drawn(doc)
    expect(button.style.getPropertyValue('--overseer-button-bg')).toBe('')
  })

  it('leaves a named colour alone rather than guessing at its value', () => {
    // `rebeccapurple` means nothing to arithmetic done here, and a shade invented for it would
    // not be a shade of it.
    const button = drawn(aDocumentWhere({}, 'rebeccapurple'))
    expect(button.style.getPropertyValue('--overseer-button-bg')).toBe('')
  })
})
