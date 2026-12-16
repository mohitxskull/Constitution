SELECT step_mm, digest, effects.id IS NOT NULL FROM intents LEFT JOIN effects USING(id) WHERE intents.id=?1
