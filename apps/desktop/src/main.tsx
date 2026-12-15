import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { App } from './App'
import './index.css'
import { tauriGateway } from './workspace/tauriGateway'

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App gateway={tauriGateway} />
  </StrictMode>,
)
