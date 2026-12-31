import { AlertTriangle, Check, Loader2, X } from 'lucide-react'
import { Fragment } from 'react'
import { plural } from '../lib/plural'
import type { Problem, ServiceSummary } from '../workspace/types'
import { problemTarget, problemsByService, totalProblems } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { ServiceAvatar } from '../shared/identity'
import { serviceStyle } from '../shared/serviceStyle'
import { useValidate } from './useValidate'

/** Workspace validation problems grouped by the service that owns them. */
export function ProblemsView({ announce }: { announce(message: string, busy?: boolean): void }) {
  const { state, dispatch } = useWorkspace()
  const { busy, validate } = useValidate(announce)
  const groups = problemsByService(state.services)
  const total = totalProblems(state.services)
  const withProblems = groups.filter((g) => g.problems.length > 0).length

  function jump(service: ServiceSummary, problem: Problem) {
    const target = problemTarget(service, problem)
    if (target) {
      dispatch({ type: 'fileOpened', ref: target })
      return
    }
    dispatch({ type: 'serviceFocused', dir: service.dir })
    dispatch({ type: 'viewChanged', view: 'files' })
  }

  const summary = total
    ? `${plural(total, 'error')} in ${withProblems} of ${plural(state.services.length, 'service')}`
    : `No problems in ${plural(state.services.length, 'service')}`

  return (
    <section className="view enter" aria-labelledby="problems-h">
      <div className="view-head">
        <span className="title-ico" aria-hidden="true"><AlertTriangle className="ico" /></span>
        <div>
          <h1 id="problems-h" tabIndex={-1}>Problems</h1>
          <span className="path">{summary}</span>
        </div>
        <div className="actions">
          <button className="btn btn-primary" onClick={() => void validate()} disabled={busy}>
            {busy ? (
              <><Loader2 className="ico spin-icon" aria-hidden="true" />Validating</>
            ) : (
              'Validate workspace'
            )}
          </button>
        </div>
      </div>
      <div className="panel" style={{ overflow: 'auto' }}>
        <table>
          <caption className="sr-only">Validation problems grouped by service</caption>
          <thead>
            <tr>
              <th scope="col">Severity</th>
              <th scope="col">Problem</th>
              <th scope="col">Location</th>
              <th scope="col"><span className="sr-only">Action</span></th>
            </tr>
          </thead>
          <tbody>
            {groups.map(({ service, problems }) => (
              <Fragment key={service.dir}>
                <tr className="grp-row">
                  <th colSpan={4} scope="colgroup">
                    <div style={serviceStyle(service.name, service.hue)}>
                      <ServiceAvatar name={service.name} hue={service.hue} />
                      <span className="mono">{service.name}</span>
                      {service.enabled === false && <span className="xs">disabled</span>}
                      {problems.length > 0 ? (
                        <span className="pill err">
                          <X className="ico" aria-hidden="true" />
                          {plural(problems.length, 'problem')}
                        </span>
                      ) : (
                        <span className="pill ok">
                          <Check className="ico" aria-hidden="true" />
                          No problems
                        </span>
                      )}
                    </div>
                  </th>
                </tr>
                {problems.map((problem, index) => {
                  const where = [service.name, problem.workflow, problem.step]
                    .filter(Boolean)
                    .join(' / ')
                  const target = `${service.name}${problem.workflow ? `:${problem.workflow}` : ''}${problem.step ? ` step ${problem.step}` : ''}`
                  return (
                    <tr key={`${service.dir}-${problem.message}-${index}`}>
                      <td>
                        <span className="pill err">
                          <X className="ico" aria-hidden="true" />
                          Error
                        </span>
                      </td>
                      <td>{problem.message}</td>
                      <td className="mono" style={{ fontSize: 12 }}>{where}</td>
                      <td>
                        <button
                          className="btn"
                          aria-label={`Jump to ${target} (problem ${index + 1})`}
                          onClick={() => jump(service, problem)}
                        >
                          Jump to
                        </button>
                      </td>
                    </tr>
                  )
                })}
              </Fragment>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  )
}
