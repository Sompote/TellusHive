# 7. Models and providers

Every agent and every bot runs on a language model, and a provider is where that model comes from: a model API on the internet, a model served on your own hardware, or a coding agent such as Claude Code that you are already signed in to. This chapter explains the **Models** page of the settings, each kind of provider, and the choices that affect speed and cost.

![Settings › Models: the default model, the vision model and the providers](images/settings-models.webp)

## The Models page

**Default model** sets the **Provider** and **Model** for every agent and bot that does not choose its own. The default is OpenRouter with `deepseek/deepseek-v4.1-flash-1017`, which uses tools and reads images. **Vision** sets the model that describes attached pictures for models that cannot see images, such as DeepSeek's own API, and without a key there, Claude Code reads the pictures instead.

Below these comes one card per provider. A model API provider has a **Base URL**, an **API key** (or the name of the environment variable that holds it, in **Key variable**), a **Default model**, a **Thinking** level, a switch for whether its models accept images, a **vLLM server** switch and **List models**, which asks the API which models it serves and so also checks the address and the key. **+ Provider (any OpenAI-compatible endpoint)** adds a provider of your own.

## Find what is on this computer

TellusHive can connect itself to the providers you already have. It scans on the first start and whenever the default model cannot run, for example when its key is missing, and the card **Find on this computer** at the top of **Settings › Models** runs the same scan with **Scan for providers**. The scan looks in three places. It reads the API keys of the providers it knows from your environment, under the names other tools use too, such as `OPENROUTER_API_KEY`, `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `DEEPSEEK_API_KEY`, `XAI_API_KEY`, `MISTRAL_API_KEY` and `GROQ_API_KEY`, and it also reads the keys that opencode has saved. It asks the usual ports of this computer for a running model server: Ollama, LM Studio, vLLM, llama.cpp and Jan. And it finds Claude Code, Codex and Antigravity.

Every key it finds is checked against the provider's model list before it is used, so a key that has expired or been revoked is listed in red with the provider's answer and is not connected. A working provider is added, or its default model is set to one it serves, and the default and vision models move to a working provider only when the current one cannot run, so a scan never changes a set-up that works. A key from the environment stays there: the provider keeps the variable's name in **Key variable** and reads it when it calls. A key found only in opencode's settings is copied into TellusHive's own settings file, which only your user account can read.

A window started from the Finder or the Dock does not see what your shell profile exports, such as a key set in `~/.zshrc`, so on macOS TellusHive asks your login shell for those variables when it starts. On Windows it reads your user and system variables, which also catches a key set after you logged in.

## The providers

| Provider | What it is | Key |
|---|---|---|
| `openrouter` | Many models through one API, the default | `OPENROUTER_API_KEY` |
| `deepseek` | DeepSeek's own API (`deepseek-chat`, `deepseek-reasoner`) | `DEEPSEEK_API_KEY` |
| `openai` | OpenAI's API | `OPENAI_API_KEY` |
| `ollama` | A local Ollama server at `http://localhost:11434/v1` | none |
| `vllm` | A vLLM server on this computer at `http://localhost:8000/v1` | none unless the server sets one |
| `vllm-vast` | A vLLM server on a rented GPU, such as Vast.ai | the server's key |
| `claude-code` | Claude Code on your Claude login | none |
| `codex` | Codex on your ChatGPT login | none |
| `antigravity` | Google Antigravity (`agy`) on your Google login | none |

A key typed into **API key** is saved in `settings.json`, which only your user account can read, and a key in the environment variable named under **Key variable** works without being saved anywhere.

## Claude Code, Codex and Antigravity as a model

Any agent or bot can run on Claude Code, Codex or Antigravity instead of a model API. Choose the provider `claude-code`, `codex` or `antigravity` for it, and it uses your subscription with no API key. The model name is optional: `sonnet`, `opus` or `haiku` for Claude Code, or empty for the program's default. The program receives the agent's own tools through TellusHive's MCP server, so it calculates, searches the standards and drives plugins like any other agent, and every call is logged in the project's `sessions/` folder. A plugin that a bot on Antigravity switches on from the chat reaches it from the next message, and the tool server writes which plugins it served, and why one failed, to the project's `sessions/mcp-server.log`.

The program writes files with TellusHive's own tools (`write_file` and `write_report`): its own file-editing and shell tools are refused, and a refused tool is shown in the chat. When the program ends a run before the work is done, as Antigravity does after a number of tool calls, the next step is told the tool calls and results it already made, so it carries on instead of starting over. The agents it hands work to run inside its tool server, and the window still follows them: the team list shows them working and done, and their tokens are counted in the task's token report.

**Settings › Coding agents** holds the settings of the three programs. Each has **Enabled**, **Program** (empty searches the usual places, and the line under the title says where it was found), **Arguments** and **Time limit**. For Claude Code and Codex, **Use my Claude subscription** and **Use my ChatGPT subscription** remove `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` from the program's environment, so a key in your shell does not override the login. Claude Code runs with `--permission-mode acceptEdits` by default, which lets it edit files in the project's work folder but not run shell commands, and Codex runs in its workspace-write sandbox.

**Scan for coding agents** at the top of **Settings › Coding agents** finds the three programs on PATH and in the folders npm, nvm, Homebrew, winget and their installers use, sets each program's path and switches it on. It also asks each program whether you are signed in, with `claude auth status` and `codex login status`, and shows the answer, such as "signed in: Claude team plan" or "signed in: ChatGPT". Antigravity has no such command, so TellusHive runs `agy models`, which only a signed-in Antigravity can answer (on Windows it keeps its login in the system's credential store), and shows the number of models it offers, such as "signed in: 27 models". A program that is installed but not signed in shows **Sign in**, which runs the program's own sign-in (`claude auth login --claudeai`, `codex login` or `agy login`) and opens your browser, and the scan runs again when you finish.

![Settings › Coding agents: Claude Code, Codex and Antigravity](images/settings-coding-agents.webp)

These programs are much slower per step than a model API, because each step starts the program with its own large system prompt, so they suit programming tasks and careful checks better than routine design steps. A team can mix providers freely, for example a coordinator on Claude Code that delegates to a designer on DeepSeek.

## Your own model on vLLM

An agent can run on an open-weight model that you serve yourself with vLLM, on this computer or on a GPU rented from a service such as Vast.ai, so your data stays on hardware you control. Start the server with tool calling switched on, because the agents work through tools:

```sh
vllm serve Qwen/Qwen3-32B --enable-auto-tool-choice --tool-call-parser hermes \
  --reasoning-parser qwen3 --max-model-len 32768 --api-key <key>
```

The tool-call parser depends on the model: `hermes` for Qwen, `llama3_json` for Llama, `mistral` for Mistral and `openai` for gpt-oss. For a server on this computer, choose the `vllm` provider and leave the key empty unless the server was started with `--api-key`. For a Vast.ai instance, set the **Base URL** of `vllm-vast` to `http://<instance public IP>:<external port>/v1` and enter the same key as `--api-key`, because that port is open to the internet. An SSH tunnel (`ssh -L 8000:localhost:8000 -p <port> root@<ip>`) avoids the open port, and the local `vllm` provider then reaches the instance.

When **Default model** is empty, the agents use the model the server lists, so you do not have to type its name. Restart TellusHive after you load a different model at the same address. Any other OpenAI-compatible provider becomes a vLLM provider with its **vLLM server** switch. Run a short task on the model you serve and check that it calls the tools correctly before you give it a design.

## Thinking

**Thinking** decides how much a model reasons before it answers: off, low, medium or high, or the provider's default. Every provider and agent starts with thinking off, because reasoning makes routine steps much slower. In one recorded pile-cap run, the designer on DeepSeek V4.1 Flash spent 85 to 176 s per step writing up to 90,000 characters of reasoning, whereas with thinking off its steps took 2 to 13 s. Switch thinking on for an agent whose work needs judgement, such as the checker, and leave it off for the drafter and the reporter. The level is set per provider in **Models**, per agent in **Teams**, and per bot in its **Setup**, and a provider that does not support it ignores it.

## A bot's own API

A bot can call its own model API instead of a shared provider, which is useful when one bot should use a different account or a model the others do not. In the bot's **Setup**, choose **Own API** under **Model** and fill in the **Base URL**, **API key** and **Model**, then click **List models** to check them. The key is kept in the bot's own file, readable only by you, and the other bots and teams are not affected.

## Token use

The window counts tokens while the agents work. The top bar shows the running total of the task, the chat shows the tokens of each step when **Show the steps in detail** is on, and a card at the end of each task gives the totals with a table by agent and model. The counts cover the agents' model calls only, so picture descriptions by the vision model, embeddings, summaries and work done inside Claude Code or Codex are not included, and no cost is shown because the app holds no prices.
