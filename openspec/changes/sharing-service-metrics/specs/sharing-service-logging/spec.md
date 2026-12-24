# Spec Delta

## MODIFIED Requirements

### Requirement: Logging documented for security reviewers
The security documentation SHALL say what the server's log holds (when rooms open and close, how many viewers join, refusals and their reasons, errors and load) and what it never holds. It SHALL also say that how long the built-in service keeps the log is not stated yet. It SHALL say what the server's metrics hold (sessions, viewer joins, refusals and load, as counts), that they never hold what the log never holds, and that the built-in service keeps them on a separate monitoring system for 30 days.

#### Scenario: Reviewer reads what is logged
- **WHEN** a security officer reads what the sharing service sees and keeps
- **THEN** they learn that the server's log shows when sessions happen and how many viewers they had, but no room ids, codes, addresses or set-up messages, and that its retention on the built-in service is not stated

#### Scenario: Reviewer reads what is counted
- **WHEN** a security officer reads what the sharing service sees and keeps
- **THEN** they learn that the built-in service's metrics count sessions and viewers without ids or addresses, and are kept for 30 days on separate monitoring
