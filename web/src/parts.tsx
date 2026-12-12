import { useEffect, useLayoutEffect, useRef, type ButtonHTMLAttributes, type ReactNode } from 'react'
import { X } from 'lucide-react'
import { H, W, type Point } from './format'

export function IconButton({
  label,
  children,
  className = '',
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { label: string }) {
  return (
    <button
      type="button"
      className={'icon-button ' + className}
      title={label}
      aria-label={label}
      {...rest}
    >
      {children}
    </button>
  )
}
export function Modal({
  title,
  close,
  children,
}: {
  title: string
  close: () => void
  children: ReactNode
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])
  return (
    <dialog
      ref={ref}
      aria-label={title}
      onCancel={close}
      onClick={(e) => {
        if (e.target === ref.current) close()
      }}
    >
      <div className="dialog-body">
        <header>
          <h2>{title}</h2>
          <IconButton label="Close" onClick={close}>
            <X />
          </IconButton>
        </header>
        {children}
      </div>
    </dialog>
  )
}
export function Code({ asm }: { asm: string }) {
  return (
    <code>
      {asm.split(/(\bx\d+\b|\b0x[\da-f]+\b|^-?\w+|-?\b\d+\b)/i).map((part, i) =>
        part ? (
          <span
            className={
              i === 1
                ? 'op'
                : /^x\d+$/i.test(part)
                  ? 'register'
                  : /^-?\d/.test(part)
                    ? 'literal'
                    : undefined
            }
            key={i}
          >
            {part}
          </span>
        ) : null,
      )}
    </code>
  )
}
export function Lens({ frame, point }: { frame: Uint8ClampedArray; point: Point }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useLayoutEffect(() => {
    const ctx = ref.current!.getContext('2d')!
    ctx.clearRect(0, 0, 7, 7)
    ctx.putImageData(new ImageData(new Uint8ClampedArray(frame), W, H), 3 - point.x, 3 - point.y)
  }, [frame, point.x, point.y])
  return (
    <span className="lens" role="img" aria-label="7 by 7 magnification">
      <canvas width={7} height={7} ref={ref} />
    </span>
  )
}
export function KeyboardHelp() {
  return (
    <section className="shortcuts">
      <p>
        Select a pixel or a sample to stop immediately before its last write. Inspect an earlier event,
        then change a register or byte to create a new branch.
      </p>
      {[
        ['Run / pause', 'Space'],
        ['Step backward / forward', '← →'],
        ['Continue backward / forward', 'Shift + ← →'],
        ['Seek to start / end', 'Home / End'],
        ['Inspect selected output', 'Enter'],
        ['Open trace / assembly / source / state', '1 2 3 4'],
        ['Reset cursor', 'R'],
        ['Show shortcuts', '?'],
        ['Dismiss', 'Esc'],
      ].map(([label, key]) => (
        <div key={key}>
          <span>{label}</span>
          <kbd>{key}</kbd>
        </div>
      ))}
      <p>
        Focus the image and use the arrow keys to move the crosshair. Press Enter to inspect. Shortcuts
        are suspended while editing.
      </p>
    </section>
  )
}
